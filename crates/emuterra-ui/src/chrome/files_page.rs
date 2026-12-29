use super::quick_connect::{dimmed, paint_state_button};
use super::*;

/// Where the **SFTP pane**'s parts go.
///
/// ## Why one function
///
/// Because the painter and the hit map must agree about where a row is: a row
/// drawn at one `y` and clicked at another is a row that does nothing, and no
/// screenshot shows it.
///
/// ## The order: **toolbar, path, reason, note, header, rows, status**
///
/// The toolbar is above the path because the buttons are about the **listing**
/// and the path is where the listing is. The reason row under the path box is
/// **always reserved** (a wrong path says why there without moving anything),
/// and the status line (`12 items · 3 selected · 5 hidden`) is under the rows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SftpPaneLayout {
    /// The band of the **toolbar**.
    pub toolbar: Band,
    /// The buttons' own bands, in [`SFTP_TOOLS`] order. A button folded into
    /// *More* has an **empty** band (and the hit map skips it).
    ///
    /// In the layout and not computed again by either reader, for the reason
    /// this struct's own doc gives: a button drawn at one `x` and clicked at
    /// another is a button that does nothing.
    pub tools: [Band; SFTP_TOOLS.len()],
    /// The separators between the shown groups (empty bands for the unused).
    pub separators: [Band; SFTP_TOOL_GROUPS.len() - 1],
    /// The *More* button, empty when every group fits.
    pub more: Band,
    /// The band of the **path box**.
    pub path: Band,
    /// The reserved row under the path box: the reason a typed path was refused.
    pub path_error: Band,
    /// The band of the **note** line: always reserved, so a note that comes
    /// and goes (*Listing...*, *Still waiting for host*) moves nothing.
    pub note: Band,
    /// The 2 px **load bar**, always reserved, directly above the rows.
    pub bar: Band,
    /// The band of the **column header**.
    pub header: Band,
    /// Where the rows go — and where a failed listing's state block goes
    /// instead of them.
    pub state: Band,
    /// The band of the **transfers** line — the queue's aggregate sentence.
    ///
    /// A band of its own and **under** the note: the note says what the pane
    /// is doing and this line says what the **queue** is doing, and two
    /// sentences on one line would be neither of them readable.
    pub transfers: Band,
    /// The sidebar's **transfer panel** (handle, totals, buttons, rows);
    /// empty while the queue has nothing live. `transfers` is its totals line.
    pub panel: crate::chrome::PanelLayout,
    /// The band of the **first row**.
    pub first_row: Band,
    /// The **status line** under the rows: the counts and the filter.
    pub status: Band,
    /// How many rows fit between the header and the status line.
    pub rows: usize,
}

/// What one button of the **SFTP pane's compact toolbar** does.
///
/// ## Why a value and not a `usize`
///
/// The buttons are named by what they do, so the painter, the hit map, the
/// screen reader and the window's handler cannot disagree about which is
/// which. The order is [`SFTP_TOOLS`], and the layout's array is that order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SftpTool {
    /// The parent folder.
    Up,
    /// The same folder again.
    Refresh,
    /// The selection into a folder this machine is told about.
    Download,
    /// A file this machine's own dialog chooses, into the folder shown.
    Upload,
    /// A whole folder this machine's own directory dialog chooses. Not a
    /// button of the toolbar (the menu and a drag carry it).
    UploadFolder,
    /// A new folder here.
    NewFolder,
    /// A new, empty file here — then *Edit* is offered.
    NewFile,
    /// The selection removed, after the confirm dialog asked.
    Delete,
    /// Shows or hides the hidden entries (a toggle).
    Hidden,
    /// Runs the SFTP channel through `sudo` (a toggle; comes in a later part).
    Sudo,
    /// The full paths of the selection (the folder when nothing is selected)
    /// on the clipboard.
    CopyPath,
    /// The quoted paths typed at the terminal prompt, without Enter.
    PathToTerminal,
    /// Follows the folder the terminal reports (a toggle).
    FollowCwd,
    /// The *More* button that holds the groups that do not fit. Not an action
    /// of its own and not one of [`SFTP_TOOLS`].
    More,
}
impl SftpTool {
    /// What the button **says** where a word is needed (a menu row).
    ///
    /// The words are the **catalogue's**: a Serbian button says *Preuzmi* where
    /// the English one says *Get*, and the English row is the word this
    /// function wrote before the catalogue had it — so no picture moves.
    pub fn label(self) -> String {
        match self {
            SftpTool::Up => emuterra_session::tr!("sftp-tool.up"),
            SftpTool::Refresh => emuterra_session::tr!("sftp-tool.refresh"),
            SftpTool::Download => emuterra_session::tr!("sftp-tool.get"),
            SftpTool::Upload => emuterra_session::tr!("sftp-tool.put"),
            SftpTool::UploadFolder => emuterra_session::tr!("sftp-tool.put-folder"),
            SftpTool::NewFolder => emuterra_session::tr!("sftp-tool.new"),
            other => other.name(),
        }
    }

    /// What the control **is called** — the screen reader's name and the
    /// tooltip's word.
    ///
    /// The catalogue's words, like the button's own label.
    pub fn name(self) -> String {
        match self {
            SftpTool::Up => emuterra_session::tr!("sftp-tool.up"),
            SftpTool::Refresh => emuterra_session::tr!("sftp-tool.refresh"),
            SftpTool::Download => emuterra_session::tr!("sftp-tool.download"),
            SftpTool::Upload => emuterra_session::tr!("sftp-tool.upload"),
            SftpTool::UploadFolder => emuterra_session::tr!("sftp-tool.upload-folder"),
            SftpTool::NewFolder => emuterra_session::tr!("sftp-tool.new-folder"),
            SftpTool::NewFile => emuterra_session::tr!("sftp-tool.new-file"),
            SftpTool::Delete => emuterra_session::tr!("sftp-tool.delete"),
            SftpTool::Hidden => emuterra_session::tr!("sftp-tool.hidden"),
            SftpTool::Sudo => emuterra_session::tr!("sftp-tool.sudo"),
            SftpTool::CopyPath => emuterra_session::tr!("sftp-tool.copy-path"),
            SftpTool::PathToTerminal => emuterra_session::tr!("sftp-tool.path-to-terminal"),
            SftpTool::FollowCwd => emuterra_session::tr!("sftp-tool.follow"),
            SftpTool::More => emuterra_session::tr!("sftp-tool.more"),
        }
    }

    /// The setting that holds the tool's key, when it has one.
    ///
    /// The tooltip prints the key from the keymap and not from a literal
    /// here, and the window's key handler reads the same setting.
    pub fn key_setting(self) -> Option<&'static str> {
        match self {
            SftpTool::Up => Some("sftp.parent_key"),
            SftpTool::Refresh => Some("sftp.refresh_key"),
            SftpTool::Download => Some("sftp.download_key"),
            SftpTool::Upload => Some("sftp.upload_key"),
            SftpTool::NewFolder => Some("sftp.new_folder_key"),
            SftpTool::NewFile => Some("sftp.new_file_key"),
            SftpTool::Delete => Some("sftp.delete_key"),
            SftpTool::Hidden => Some("sftp.hidden_key"),
            SftpTool::CopyPath => Some("sftp.copy_path_key"),
            SftpTool::PathToTerminal => Some("sftp.path_to_terminal_key"),
            SftpTool::UploadFolder | SftpTool::Sudo | SftpTool::FollowCwd | SftpTool::More => None,
        }
    }

    /// The **use** the manifest holds for this button.
    pub fn icon(self) -> crate::icons::IconId {
        crate::icons::icon_for_key(match self {
            SftpTool::Up => "sftp-tool.up",
            SftpTool::Refresh => "sftp-tool.refresh",
            SftpTool::Download => "sftp-tool.download",
            SftpTool::Upload => "sftp-tool.upload",
            SftpTool::UploadFolder => "sftp-tool.upload-folder",
            SftpTool::NewFolder => "sftp-tool.new-folder",
            SftpTool::NewFile => "sftp-tool.new-file",
            SftpTool::Delete => "sftp-tool.delete",
            SftpTool::Hidden => "sftp-tool.hidden",
            SftpTool::Sudo => "sftp-tool.sudo",
            SftpTool::CopyPath => "sftp-tool.copy-path",
            SftpTool::PathToTerminal => "sftp-tool.path-to-terminal",
            SftpTool::FollowCwd => "sftp-tool.follow",
            SftpTool::More => "files-tool.more",
        })
        .expect("every Files button has an icon in the command table")
    }

    /// Whether the button is a **toggle** (it has a pressed look).
    pub fn is_toggle(self) -> bool {
        matches!(
            self,
            SftpTool::Hidden | SftpTool::Sudo | SftpTool::FollowCwd
        )
    }
}

/// The buttons of the sidebar toolbar, in the order they are drawn and
/// clicked: the groups of [`SFTP_TOOL_GROUPS`] one after the other.
pub const SFTP_TOOLS: [SftpTool; 12] = [
    SftpTool::Up,
    SftpTool::Refresh,
    SftpTool::Download,
    SftpTool::Upload,
    SftpTool::NewFolder,
    SftpTool::NewFile,
    SftpTool::Delete,
    SftpTool::Hidden,
    SftpTool::Sudo,
    SftpTool::CopyPath,
    SftpTool::PathToTerminal,
    SftpTool::FollowCwd,
];

/// How [`SFTP_TOOLS`] is split into groups: Navigate, Transfer, Create, Change,
/// View, Path. A 1 px separator stands between two groups, and when the sidebar
/// is narrow the **trailing** groups fold into *More*.
pub const SFTP_TOOL_GROUPS: [&[SftpTool]; 6] = [
    &[SftpTool::Up, SftpTool::Refresh],
    &[SftpTool::Download, SftpTool::Upload],
    &[SftpTool::NewFolder, SftpTool::NewFile],
    &[SftpTool::Delete],
    &[SftpTool::Hidden, SftpTool::Sudo],
    &[
        SftpTool::CopyPath,
        SftpTool::PathToTerminal,
        SftpTool::FollowCwd,
    ],
];

/// What the window says about one toolbar button right now.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SftpToolState {
    /// Whether the button can act.
    pub enabled: bool,
    /// Whether a toggle is on (its pressed look).
    pub pressed: bool,
    /// Why the button cannot act: the tooltip says it.
    pub reason: Option<String>,
}

impl SftpToolState {
    /// A button that can act.
    pub fn on() -> SftpToolState {
        SftpToolState {
            enabled: true,
            pressed: false,
            reason: None,
        }
    }

    /// A button that cannot act, with the reason the tooltip says.
    pub fn off(reason: impl Into<String>) -> SftpToolState {
        SftpToolState {
            enabled: false,
            pressed: false,
            reason: Some(reason.into()),
        }
    }
}

/// Where the toolbar's buttons, separators and *More* button go (a pure
/// function of widths, so a test can ask it without a window).
#[derive(Debug, Clone, PartialEq)]
pub struct ToolbarPlan {
    /// How many whole groups are shown.
    pub shown_groups: usize,
    /// The x of every button of the shown groups, in [`SFTP_TOOLS`] order; the
    /// folded ones have none.
    pub tool_x: Vec<Option<f32>>,
    /// The x of the separator after each shown group but the last.
    pub separator_x: Vec<f32>,
    /// The x of the *More* button, when a group is folded.
    pub more_x: Option<f32>,
}

/// Lays the groups of buttons out in `room` pixels starting at `x0`.
///
/// Buttons are `slot` wide with `gap` between them; a group boundary is a gap,
/// a `sep`-wide line, and a gap. The **trailing groups fold** into a *More*
/// button (a slot) when they do not fit — never wrap, never clip — and at
/// least the first group stays.
pub fn plan_toolbar(
    x0: f32,
    room: f32,
    slot: f32,
    gap: f32,
    sep: f32,
    groups: &[usize],
) -> ToolbarPlan {
    let total: usize = groups.iter().sum();
    let place = |n: usize, with_more: bool| -> (Vec<Option<f32>>, Vec<f32>, Option<f32>, f32) {
        let mut x = x0;
        let mut tool_x = Vec::with_capacity(total);
        let mut seps = Vec::new();
        for (index, size) in groups.iter().enumerate() {
            if index >= n {
                tool_x.extend(std::iter::repeat_n(None, *size));
                continue;
            }
            for _ in 0..*size {
                tool_x.push(Some(x));
                x += slot + gap;
            }
            // `x` is a gap past the last button of the group.
            x -= gap;
            if index + 1 < n {
                seps.push(x + gap);
                x += gap + sep + gap;
            }
        }
        let mut more = None;
        if with_more {
            x += gap + sep + gap;
            seps.push(x - gap - sep);
            more = Some(x);
            x += slot;
        }
        (tool_x, seps, more, x - x0)
    };
    let all = groups.len();
    let (tool_x, seps, more, width) = place(all, false);
    if width <= room || all <= 1 {
        return ToolbarPlan {
            shown_groups: all,
            tool_x,
            separator_x: seps,
            more_x: more,
        };
    }
    for n in (1..all).rev() {
        let (tool_x, seps, more, width) = place(n, true);
        if width <= room || n == 1 {
            return ToolbarPlan {
                shown_groups: n,
                tool_x,
                separator_x: seps,
                more_x: more,
            };
        }
    }
    unreachable!("the loop returns at n == 1")
}

/// How much smaller than the window's toolbar the SFTP strip is.
///
/// The strip's **band** is the control height (28 px at the shipped scale) and
/// its icon is `ui.toolbar_icon_px × 0.8` and never smaller than
/// `ui.small_icon_px`, which is the size a tree row or a tab already uses.
pub(super) const SFTP_TOOLBAR_SCALE: f32 = 0.8;

/// The edge of one **SFTP toolbar icon**, in pixels.
pub fn sftp_tool_icon_px(cfg: &ChromeConfig) -> f32 {
    (cfg.toolbar_icon_px * SFTP_TOOLBAR_SCALE).max(cfg.small_icon_px)
}

/// The height of the **SFTP toolbar**, in pixels.
pub fn sftp_toolbar_height(cfg: &ChromeConfig) -> f32 {
    (cfg.toolbar_height * SFTP_TOOLBAR_SCALE)
        .max(sftp_tool_icon_px(cfg) + cfg.spacing_unit)
        .max(0.0)
}

/// The layout of the SFTP pane, for the given sidebar.
///
/// Both lines under the path are **reserved**: the note and the transfers
/// line are the two sentences the pane may show, and a layout that reserved
/// only one of them would put the first row where the other one goes.
pub fn sftp_pane_layout(l: &Layout, cfg: &ChromeConfig, m: &Measurer<'_>) -> SftpPaneLayout {
    sftp_pane_layout_for(l, cfg, m, true)
}

/// The edge, in pixels, between the sidebar and the SFTP path field.
pub fn sftp_path_inset(cfg: &ChromeConfig) -> f32 {
    cfg.units(1.0)
}

/// The **path field's** own box inside the path band: inset from the sidebar's
/// edges (the scrollbar column is the list's, the field is not under it), and a
/// half unit above and below.
pub fn sftp_path_field(path: Band, cfg: &ChromeConfig) -> Band {
    let inset = sftp_path_inset(cfg);
    Band::at(
        path.x + inset,
        path.y + cfg.units(0.5),
        (path.w - 2.0 * inset).max(0.0),
        (path.h - cfg.units(1.0)).max(0.0),
    )
}

/// The drop-down arrow's own band at the right end of a path field: the click
/// target that opens the list.
pub fn path_box_arrow(field: Band, cfg: &ChromeConfig) -> Band {
    let w = (field.h).min(field.w * 0.5).max(0.0);
    let _ = cfg;
    Band::at(field.x + field.w - w, field.y, w, field.h)
}

/// The folder icon's band at the left end of a path field.
pub fn path_box_icon(field: Band, cfg: &ChromeConfig) -> Band {
    let edge = cfg.small_icon_px.min(field.h);
    Band::at(
        field.x + cfg.units(0.5),
        field.y + (field.h - edge) * 0.5,
        edge,
        edge,
    )
}

/// The band of the path box's **text**: between the folder icon and the arrow.
pub fn path_box_text(field: Band, cfg: &ChromeConfig) -> Band {
    let icon = path_box_icon(field, cfg);
    let arrow = path_box_arrow(field, cfg);
    let x = icon.x + icon.w + cfg.units(0.5);
    Band::at(x, field.y, (arrow.x - x).max(0.0), field.h)
}

/// Which of the sidebar pane's optional rows are there.
///
/// A row that has nothing to say has no height, so the toolbar, the path box
/// and the header stand directly under one another.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SftpRows {
    /// How many transfers the sidebar's panel has and how many rows it wants.
    pub panel: crate::chrome::PanelWant,
    /// The reason a typed path was refused.
    pub error: bool,
}

impl SftpRows {
    /// The rows a view needs.
    pub fn of(view: &SftpPaneView) -> Self {
        Self {
            panel: view.queue.want(),
            error: view.path_error.is_some(),
        }
    }
}

impl From<bool> for SftpRows {
    /// Only the transfers line is asked for; no error and no note.
    fn from(transfers: bool) -> Self {
        Self {
            panel: crate::chrome::PanelWant {
                total: u8::from(transfers),
                pref: 3,
            },
            error: false,
        }
    }
}

/// [`sftp_pane_layout`], with the transfers line **only when the queue says
/// something**: an empty line between the path and the first row is a blank
/// row that says nothing.
pub fn sftp_pane_layout_for(
    l: &Layout,
    cfg: &ChromeConfig,
    _m: &Measurer<'_>,
    rows: impl Into<SftpRows>,
) -> SftpPaneLayout {
    let rows: SftpRows = rows.into();
    let line = cfg.tree_row_height;
    let tokens = crate::look::FormTokens::from(cfg);
    let slot = tokens.button_h;
    let gap = (4.0 * cfg.scale).round().max(1.0);
    let sep = cfg.scale.round().max(1.0);
    let toolbar_h = sftp_toolbar_height(cfg).max(slot);
    let pad = cfg.spacing_unit;
    let room = (l.sidebar.w - 2.0 * pad).max(0.0);
    let toolbar = Band::at(l.sidebar.x, l.sidebar.y, l.sidebar.w, toolbar_h);
    let group_sizes: Vec<usize> = SFTP_TOOL_GROUPS.iter().map(|g| g.len()).collect();
    let plan = plan_toolbar(l.sidebar.x + pad, room, slot, gap, sep, &group_sizes);
    let mut tools = [Band::at(0.0, 0.0, 0.0, 0.0); SFTP_TOOLS.len()];
    for (band, x) in tools.iter_mut().zip(&plan.tool_x) {
        if let Some(x) = x {
            *band = Band::at(*x, toolbar.y + (toolbar_h - slot) * 0.5, slot, slot);
        }
    }
    let mut separators = [Band::at(0.0, 0.0, 0.0, 0.0); SFTP_TOOL_GROUPS.len() - 1];
    let inset = (toolbar_h * 0.2).round();
    for (band, x) in separators.iter_mut().zip(&plan.separator_x) {
        *band = Band::at(
            *x,
            toolbar.y + inset,
            sep,
            (toolbar_h - 2.0 * inset).max(0.0),
        );
    }
    let more = plan.more_x.map_or(Band::at(0.0, 0.0, 0.0, 0.0), |x| {
        Band::at(x, toolbar.y + (toolbar_h - slot) * 0.5, slot, slot)
    });
    let path_h = line + cfg.units(1.0);
    let path = Band::at(l.sidebar.x, toolbar.y + toolbar_h, l.sidebar.w, path_h);
    // The reason a typed path was refused has a row of **one text line**, and
    // only while there is a reason: an empty band between the path and the
    // toolbar is a gap that says nothing. The row appears with the refusal,
    // which the person has just caused by pressing Enter, so the list moves
    // once, on their own action.
    let error_h = if rows.error { line } else { 0.0 };
    let path_error = Band::at(l.sidebar.x, path.y + path_h, l.sidebar.w, error_h);
    let bar_h = (2.0 * cfg.scale).round().max(1.0);
    let bar = Band::at(l.sidebar.x, path_error.y + error_h, l.sidebar.w, bar_h);
    let header = Band::at(l.sidebar.x, bar.y + bar_h, l.sidebar.w, line);
    let first_row = Band::at(l.sidebar.x, header.y + line, l.sidebar.w, line);
    let status_y = (l.sidebar.y + l.sidebar.h - line).max(first_row.y);
    let status = Band::at(l.sidebar.x, status_y, l.sidebar.w, line);
    // The note (what the pane is doing, and the Cancel of a slow listing)
    // takes the **status line's** place while it has something to say: that
    // row is always there, so the note moves nothing and leaves no empty band
    // between the toolbar and the header.
    let note = status;
    // The transfer panel stands on the status row; two list rows always stay
    // above it.
    let panel = crate::chrome::panel_layout(
        l,
        cfg,
        rows.panel,
        first_row.y + 2.0 * cfg.tree_row_pitch,
        status.y,
    );
    let transfers = panel.totals;
    let list_end = if panel.is_shown() {
        panel.panel.y
    } else {
        status.y
    };
    let room = (list_end - first_row.y).max(0.0);
    let state = Band::at(l.sidebar.x, first_row.y, l.sidebar.w, room);
    // The rows **step** by the pitch, so the capacity counts rows that **fit**
    // at that step, not rows that fit packed.
    let pitch = cfg.tree_row_pitch;
    let capacity = if room < line {
        0.0
    } else {
        ((room - line) / pitch).floor() + 1.0
    };
    SftpPaneLayout {
        toolbar,
        tools,
        separators,
        more,
        path,
        path_error,
        note,
        bar,
        header,
        state,
        transfers,
        panel,
        first_row,
        status,
        rows: capacity.max(0.0) as usize,
    }
}

/// What the **SFTP pane** shows.
///
/// ## Why the painter gets a **view** and not the model
///
/// Because the painter must not walk the pane's model and decide for itself
/// which rows are on the screen: the row that is drawn and the row that is
/// clicked have to be the same row, and the **hit map** and the painter read
/// this one list.
#[derive(Debug, Clone, PartialEq)]
pub struct SftpPaneView {
    /// The directory the pane is in.
    pub path: String,
    /// The **alias** of the session this pane belongs to — the session's
    /// identity, and not the tab's title.
    ///
    /// It is drawn in front of the path, so the pane says **which host** it
    /// is looking at.
    pub alias: Option<String>,
    /// The pane's **location** — `demo:/incoming`.
    ///
    /// The alias and the folder, and the folder the terminal reported when
    /// the pane's own path is the protocol's `.`.
    pub location: String,
    /// The **path field**, when the browser is editing it.
    ///
    /// `None` when the path is the pane's own label; `Some` when a click or
    /// `sftp.path_key` gave it the caret, and the painter then draws the
    /// field, its selection and its caret instead of the muted label.
    pub path_edit: Option<SftpPathView>,
    /// The failed listing, as a block: title, reason, remedy and the server's
    /// own words. When it is `Some` the rows are not shown and the block takes
    /// their place.
    pub state: Option<crate::file_state::StateBlock>,
    /// Whether the block's **Details** are open.
    pub details_open: bool,
    /// How far the wait for the listing has got.
    pub load: crate::file_state::LoadPhase,
    /// Whether skeleton rows stand in the rows' place (no old rows, and a
    /// second of waiting).
    pub skeleton: bool,
    /// The sentence the pane shows — *"listing…"*, *"the server stopped
    /// answering"*, *"the listing was cut at 1000 entries"* — and the empty
    /// string when there is nothing to say.
    pub note: String,
    /// The sidebar's **transfer panel**: the live rows of the one queue the
    /// Files page also draws, with their totals. No rows, no panel.
    pub queue: crate::chrome::SidebarQueueView,
    /// The rows, in the order they are shown.
    pub rows: Vec<crate::sftp_pane::PaneRow>,
    /// The index of the **first shown row** — the pane's scroll.
    ///
    /// The view carried only the **visible slice** of the rows, so the painter
    /// could not draw a scrollbar that said anything: a thumb's place is the
    /// share of the listing that is scrolled past, and that number was not in
    /// the view.
    pub first: usize,
    /// How many rows the listing holds.
    ///
    /// The thumb's **length** is the share of the listing that fits on the
    /// screen, and a share of what? The listing.
    pub total: usize,
    /// Whether the browser has the keyboard (a click gave it).
    pub focused: bool,
    /// Whether the remote side is reached over **SCP** (`sftp.mode`): the
    /// header then shows the `SCP` badge beside the path.
    pub scp: bool,
    /// Whether the channel runs through `sudo`: the header shows the `sudo`
    /// badge in the warning colour.
    pub sudo: bool,
    /// What each toolbar button can do right now, in [`SFTP_TOOLS`] order.
    pub tools: Vec<SftpToolState>,
    /// Why the last typed path was refused (the reserved row under the box).
    pub path_error: Option<String>,
    /// Whether the path box's drop-down is open (the arrow's pressed look).
    pub path_menu_open: bool,
    /// The columns, left to right, with the width each has on this frame.
    pub columns: Vec<SftpColumnView>,
    /// The status line: `12 items · 3 selected (4.1 MiB) · 5 hidden`.
    pub status: String,
    /// The list floating over the browser (the path box's drop-down or the
    /// toolbar's *More* menu), when one is open.
    pub float: Option<crate::path_box::FloatList>,
}

/// The **floors** of the sidebar's columns: the Size column is never narrower
/// than its widest value (`999.9 MiB`, the widest unit) and its own heading with the sort arrow,
/// both with the cell's padding. A size is a fact and is never cut; the name
/// gives way instead.
pub fn sftp_column_floors(
    m: &Measurer<'_>,
    cfg: &ChromeConfig,
    columns: &[SftpColumnView],
) -> std::collections::BTreeMap<crate::sidebar_columns::Column, f32> {
    let mut floors = std::collections::BTreeMap::new();
    let pad = cfg.units(1.0);
    for column in columns {
        if column.column == crate::sidebar_columns::Column::Size {
            // The widest value of any unit: `M` is wider than `G`, so `999.9 GiB`
            // is not the widest.
            // Digits are not all the same width in a proportional face, so each
            // digit is tried: `000.0` and `999.9` and `888.8` are different widths.
            let mut value = 0.0_f32;
            for digit in '0'..='9' {
                for unit in ["KiB", "MiB", "GiB", "TiB"] {
                    value = value.max(m.width(&format!("{digit}{digit}{digit}.{digit} {unit}")));
                }
                value = value.max(m.width(&format!("{digit}{digit}{digit}{digit} B")));
            }
            let heading = m.width(&column.label) + pad + m.width("\u{25B2}");
            floors.insert(column.column, value.max(heading) + 2.0 * pad);
        }
    }
    floors
}

/// The bands of the column headings, left to right, across `header` (less
/// the scrollbar's strip). One function for the painter, the hit map and the
/// drag handler.
pub fn sftp_column_bands(
    m: &Measurer<'_>,
    cfg: &ChromeConfig,
    header: Band,
    columns: &[SftpColumnView],
) -> Vec<Band> {
    if columns.is_empty() || header.is_empty() {
        return Vec::new();
    }
    let total = (header.w - cfg.scrollbar_width).max(0.0);
    let stored: std::collections::BTreeMap<String, u32> = columns
        .iter()
        .filter(|c| c.width > 0)
        .map(|c| (c.column.key().to_string(), c.width))
        .collect();
    let list: Vec<crate::sidebar_columns::Column> = columns.iter().map(|c| c.column).collect();
    let char_w = m.width("0");
    // A column that would have to be drawn narrower than it asked for (a date
    // cut to `2...`) is **left out** of the narrow sidebar, last first, rather
    // than shown cut: the heading menu still lists it and a wider sidebar
    // shows it again. Name and Size are never left out.
    use crate::sidebar_columns::Column;
    let floors = sftp_column_floors(m, cfg, columns);
    let mut shown = list.clone();
    let widths_shown = loop {
        let widths = crate::sidebar_columns::layout_columns_floored(
            total,
            &shown,
            &stored,
            cfg.scale,
            char_w,
            char_w * 8.0,
            &floors,
        );
        let squeezed = (0..shown.len()).rev().find(|&i| {
            let column = shown[i];
            let asked = stored
                .get(column.key())
                .map(|w| *w as f32 * cfg.scale)
                .unwrap_or(column.default_chars() * char_w);
            !matches!(column, Column::Name | Column::Size) && widths[i] + 0.5 < asked
        });
        match squeezed {
            Some(i) => {
                shown.remove(i);
            }
            None => break widths,
        }
    };
    let mut next = widths_shown.into_iter();
    let widths: Vec<f32> = list
        .iter()
        .map(|column| {
            if shown.contains(column) {
                next.next().unwrap_or(0.0)
            } else {
                0.0
            }
        })
        .collect();
    let mut x = header.x;
    widths
        .into_iter()
        .map(|w| {
            let band = Band::at(x, header.y, w, header.h);
            x += w;
            band
        })
        .collect()
}

/// Where the open floating list of the sidebar is drawn: under (or over) its
/// anchor, inside the sidebar.
///
/// One function for the painter and the window's handlers, so the entry that
/// is drawn is the entry that is clicked.
pub fn sftp_float_layout(
    l: &Layout,
    cfg: &ChromeConfig,
    m: &Measurer<'_>,
    rows: SftpRows,
    float: &crate::path_box::FloatList,
) -> DropdownLayout {
    let place = sftp_pane_layout_for(l, cfg, m, rows);
    let anchor = match float.owner {
        crate::path_box::FloatOwner::Path(_) => sftp_path_field(place.path, cfg),
        // The list is wider than the button (its entries are the tools'
        // names), right-aligned to it and never wider than the sidebar.
        crate::path_box::FloatOwner::SidebarMore => {
            let w = (190.0 * cfg.scale).min(l.sidebar.w);
            let x = (place.more.x + place.more.w - w).max(l.sidebar.x);
            Band::at(x, place.more.y, w, place.more.h)
        }
        crate::path_box::FloatOwner::SidebarColumns => place.header,
        // The page's lists have their own layout ([`files_float_layout`]).
        crate::path_box::FloatOwner::PageColumns(_)
        | crate::path_box::FloatOwner::QueueSpeed
        | crate::path_box::FloatOwner::QueueWhenDone => place.header,
    };
    // A list may be wider than the *More* button, never wider than the sidebar.
    let bounds = Band::at(l.sidebar.x, l.sidebar.y, l.sidebar.w, l.sidebar.h);
    dropdown_layout(
        m,
        cfg,
        &anchor,
        &bounds,
        &float.options,
        float.list.scroll,
        cfg.tree_row_height,
    )
}

/// The geometry of the page's open list: the one answer for the painter and
/// the window's click handler.
pub fn files_float_layout(
    cfg: &ChromeConfig,
    m: &Measurer<'_>,
    layout: &FilesPageLayout,
    float: &crate::path_box::FloatList,
) -> DropdownLayout {
    use crate::path_box::{FloatOwner, PathPlacement};
    use crate::transfer_queue::PaneSide;
    let header = |side: PaneSide| {
        let (area, columns) = match side {
            PaneSide::Local => (layout.local, &layout.local_columns),
            PaneSide::Remote => (layout.remote, &layout.remote_columns),
        };
        Band::at(area.x, area.y, area.w, columns.header.h)
    };
    let anchor = match float.owner {
        FloatOwner::Path(PathPlacement::Page(PaneSide::Local)) => layout.local_field,
        FloatOwner::Path(PathPlacement::Page(PaneSide::Remote)) => layout.remote_field,
        FloatOwner::PageColumns(side) => header(side),
        FloatOwner::QueueSpeed | FloatOwner::QueueWhenDone => {
            let key = if float.owner == FloatOwner::QueueSpeed {
                crate::transfer_queue::SPEED
            } else {
                crate::transfer_queue::WHEN_DONE
            };
            FILES_QUEUE_BUTTONS
                .iter()
                .position(|k| *k == key)
                .and_then(|i| layout.queue_buttons.get(i))
                .copied()
                .unwrap_or(layout.transfers)
        }
        // Sidebar owners have their own layout.
        _ => Band::at(0.0, 0.0, 0.0, 0.0),
    };
    dropdown_layout(
        m,
        cfg,
        &anchor,
        &layout.page,
        &float.options,
        float.list.scroll,
        cfg.tree_row_height,
    )
}

/// One column of the sidebar browser as the painter and the hit map read it.
#[derive(Debug, Clone, PartialEq)]
pub struct SftpColumnView {
    /// Which column it is.
    pub column: crate::sidebar_columns::Column,
    /// Its heading.
    pub label: String,
    /// The width the person dragged it to, in pixels at scale 1 (`0` when it
    /// never was: the column then has its default).
    pub width: u32,
    /// `Some(descending)` when the listing is sorted by this column.
    pub sorted: Option<bool>,
}

/// The **path field** of the SFTP pane, as the painter reads it.
///
/// The value, the caret and the selection are the [`crate::field::Field`]'s —
/// this is the projection the painter may see, and it is built by the window
/// so a painter never walks the field and decides for itself where the caret
/// is.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SftpPathView {
    /// What is drawn — [`crate::field::Field::display`], which for a path is
    /// the path itself.
    pub text: String,
    /// Where the caret sits, in **characters** — the unit every edit moves by,
    /// and the unit the selection is in.
    pub caret: usize,
    /// The selection, as two **character** indices in order.
    pub selection: Option<(usize, usize)>,
}

// ── The Files page ──────────────────────────────────────

/// A button of the **Files page**'s toolbar.
///
/// The **value** and not an index, for the reason [`Hit::SftpTool`] carries its
/// value: the buttons are named things, and an index would be a second answer to
/// which one a click landed on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FilesPageTool {
    /// The parent folder.
    Up,
    /// The same folder again.
    Refresh,
    /// The selection into a folder on **this** machine — the OS's Save dialog.
    Download,
    /// This machine's selection into the folder shown — the OS's Open dialog.
    Upload,
    /// A whole folder into the folder shown — the OS's directory dialog.
    UploadFolder,
    /// A new folder here.
    NewFolder,
    /// The **rename** of the entry under the cursor, in the pane the keyboard
    /// is in.
    Rename,
    /// The selection into the **other** pane.
    Copy,
    /// The selection into the other pane, **moved**.
    Move,
    /// The comparison of the two folders.
    Sync,
    /// *Compare*: marks what differs between the two panes' folders. Not in
    /// the pane toolbars; the command bar has it.
    Compare,
    /// The **properties** of the entry under the cursor.
    Properties,
    /// The **permissions** of the entry under the cursor.
    Permissions,
    /// The **edit** of the entry under the cursor.
    Edit,
    /// The **removal** of the entry under the cursor, in the pane the keyboard
    /// is in — after the **confirm** panel asked.
    Delete,
    /// The **More** button — the menu that holds the pane's commands that do
    /// not fit in the row.
    ///
    /// It is **not** a command of its own: it opens the menu that holds the
    /// rest, and the menu's rows are the commands themselves.
    More,
}
impl FilesPageTool {
    /// The button's **key** in the catalogue.
    ///
    /// The key is written **once**, here, and both the painter and the CLI's
    /// parity walk read it: a button that carried a second spelling of its own
    /// word would be a word the walk never saw — and a control the walk never
    /// saw is a GUI action with no CLI answer.
    pub const fn label_key(self) -> &'static str {
        match self {
            FilesPageTool::Up => "context.up",
            FilesPageTool::Refresh => "context.refresh",
            FilesPageTool::Download => "context.download",
            FilesPageTool::Upload => "context.upload",
            FilesPageTool::UploadFolder => "context.upload-folder",
            FilesPageTool::NewFolder => "context.new-folder",
            FilesPageTool::Rename => "transfer-queue.rename-entry",
            FilesPageTool::Copy => "transfer-queue.copy",
            FilesPageTool::Move => "transfer-queue.move",
            FilesPageTool::Sync => "transfer-queue.sync",
            FilesPageTool::Compare => "files-command.compare",
            FilesPageTool::Properties => "transfer-queue.properties",
            FilesPageTool::Permissions => "transfer-queue.permissions",
            FilesPageTool::Edit => "transfer-queue.edit",
            FilesPageTool::Delete => "context.delete",
            FilesPageTool::More => "files-tool.more",
        }
    }

    /// The **use** the icon manifest holds for this button: the Files page's
    /// toolbar is icons, and the word is the tooltip and the a11y name.
    pub fn icon(self) -> crate::icons::IconId {
        crate::icons::icon_for_key(match self {
            FilesPageTool::Up => "sftp-tool.up",
            FilesPageTool::Refresh => "sftp-tool.refresh",
            FilesPageTool::Download => "sftp-tool.download",
            FilesPageTool::Upload => "sftp-tool.upload",
            FilesPageTool::UploadFolder => "sftp-tool.upload-folder",
            FilesPageTool::NewFolder => "sftp-tool.new-folder",
            FilesPageTool::Rename => "files-tool.rename",
            FilesPageTool::Copy => "files-tool.copy",
            FilesPageTool::Move => "files-tool.move",
            FilesPageTool::Sync => "files-tool.sync",
            FilesPageTool::Compare => "files-tool.sync",
            FilesPageTool::Properties => "files-tool.properties",
            FilesPageTool::Permissions => "files-tool.permissions",
            FilesPageTool::Edit => "files_edit",
            FilesPageTool::Delete => "files-tool.delete",
            FilesPageTool::More => "files-tool.more",
        })
        .expect("every Files page button has an icon in the command table")
    }

    /// The button's **word** — the catalogue's, in **both** catalogues.
    ///
    /// The words are the ones the browser's menu already uses, and not new
    /// ones: a button that says *Download* and a menu row that says
    /// *Download…* are one name for one action.
    pub fn label(self) -> String {
        emuterra_session::tr!(self.label_key())
    }

    /// The button's **name** for the hit dump and a driving script.
    ///
    /// A name and not the label: the label is localised, and a script that
    /// matched *Download* would be a script that stopped working in Serbian
    /// — the same reason [`crate::settings_page::PageButton::name`] is a name
    /// and not a word.
    pub fn name(self) -> &'static str {
        match self {
            FilesPageTool::Up => "up",
            FilesPageTool::Refresh => "refresh",
            FilesPageTool::Download => "download",
            FilesPageTool::Upload => "upload",
            FilesPageTool::UploadFolder => "upload-folder",
            FilesPageTool::NewFolder => "new-folder",
            FilesPageTool::Rename => "rename",
            FilesPageTool::Copy => "copy",
            FilesPageTool::Move => "move",
            FilesPageTool::Sync => "sync",
            FilesPageTool::Compare => "compare",
            FilesPageTool::Properties => "properties",
            FilesPageTool::Permissions => "permissions",
            FilesPageTool::Edit => "edit",
            FilesPageTool::Delete => "delete",
            FilesPageTool::More => "more",
        }
    }

    /// The **action key** the button answers by — the panel's own key, so the
    /// answer is one answer and not two.
    ///
    /// `""` for the three that are **not** transfer actions: they answer by
    /// their own name, and the page's own door carries them.
    pub fn key(self) -> &'static str {
        match self {
            FilesPageTool::Copy => crate::transfer_queue::COPY,
            FilesPageTool::Move => crate::transfer_queue::MOVE,
            FilesPageTool::Sync => crate::transfer_queue::SYNC,
            FilesPageTool::Properties => crate::transfer_queue::PROPERTIES,
            FilesPageTool::Permissions => crate::transfer_queue::PERMISSIONS,
            FilesPageTool::Edit => crate::transfer_queue::EDIT,
            FilesPageTool::Up
            | FilesPageTool::Refresh
            | FilesPageTool::Download
            | FilesPageTool::Upload
            | FilesPageTool::UploadFolder
            | FilesPageTool::NewFolder
            | FilesPageTool::Rename
            | FilesPageTool::Delete
            | FilesPageTool::Compare
            | FilesPageTool::More => "",
        }
    }
}

/// The **thirteen** buttons of the Files page's toolbar, in the order they are
/// drawn and clicked.
///
/// The pane's own tools come **first** — the person is in a folder, and the
/// folder's own verbs are the ones they reach for — and the page's own
/// transfer actions and the **entry's** own actions come after them.
///
/// The panel had eleven buttons too, and **every key** it answered by is still
/// a key the window answers by: a door that went away with the panel would be
/// a door nobody has any more.
pub const FILES_PAGE_TOOLS: [FilesPageTool; 14] = [
    FilesPageTool::Up,
    FilesPageTool::Refresh,
    FilesPageTool::Download,
    FilesPageTool::Upload,
    FilesPageTool::UploadFolder,
    FilesPageTool::NewFolder,
    FilesPageTool::Rename,
    FilesPageTool::Copy,
    FilesPageTool::Move,
    FilesPageTool::Sync,
    FilesPageTool::Properties,
    FilesPageTool::Permissions,
    FilesPageTool::Edit,
    FilesPageTool::Delete,
];

/// The pane's **row** of buttons — the six commands and the *More* menu.
///
/// ## The shape
///
/// "Per pane: **one** row — path field (field component, breadcrumb-able) and
/// a ghost icon toolbar: Up, Refresh │ Download/Upload (the direction this
/// pane sends), New folder │ Rename, Delete │ **⋯ More** menu."
///
/// The **direction** is the pane's own: the local pane sends **uploads** and
/// the remote pane sends **downloads**, so each pane's row carries the command
/// that leaves it. The other direction is in the *More* menu ✓ — no command
/// goes away.
pub fn files_pane_toolbar(side: crate::transfer_queue::PaneSide) -> Vec<FilesPageTool> {
    let direction = match side {
        crate::transfer_queue::PaneSide::Local => FilesPageTool::Upload,
        crate::transfer_queue::PaneSide::Remote => FilesPageTool::Download,
    };
    vec![
        FilesPageTool::Up,
        FilesPageTool::Refresh,
        direction,
        FilesPageTool::NewFolder,
        FilesPageTool::Rename,
        FilesPageTool::Delete,
        FilesPageTool::More,
    ]
}

/// The commands the pane's **More** menu holds.
///
/// The eight that do not fit in the row: the direction the pane does **not**
/// send, *Upload folder*, and the entry's own actions (*Copy*, *Move*,
/// *Sync*, *Properties*, *Permissions*, *Edit*).
///
/// The row and the menu together are **every** command of
/// [`FILES_PAGE_TOOLS`] — the row holds seven of the fourteen and the menu the
/// other seven — and the test says so.
pub fn files_pane_more_menu(side: crate::transfer_queue::PaneSide) -> Vec<FilesPageTool> {
    let other = match side {
        crate::transfer_queue::PaneSide::Local => FilesPageTool::Download,
        crate::transfer_queue::PaneSide::Remote => FilesPageTool::Upload,
    };
    vec![
        other,
        FilesPageTool::UploadFolder,
        FilesPageTool::Copy,
        FilesPageTool::Move,
        FilesPageTool::Sync,
        FilesPageTool::Properties,
        FilesPageTool::Permissions,
        FilesPageTool::Edit,
    ]
}

/// The **queue's** own buttons, in the order they are drawn.
///
/// The queue's actions act on a **transfer**, and the transfer they act on is
/// the **chosen** row — the row the person clicked. They are in the Transfers
/// area's own heading row, because they are the queue's and not the pane's.
pub const FILES_QUEUE_BUTTONS: [&str; 10] = [
    crate::transfer_queue::PAUSE,
    crate::transfer_queue::RESUME,
    crate::file_ops_dialog::CANCEL,
    crate::transfer_queue::CANCEL_ALL,
    crate::transfer_queue::MOVE_UP,
    crate::transfer_queue::MOVE_DOWN,
    crate::transfer_queue::SPEED,
    crate::transfer_queue::PAUSE_ALL,
    crate::transfer_queue::RESUME_ALL,
    crate::transfer_queue::WHEN_DONE,
];

/// The **queue's** own buttons' words — the catalogue's keys.
///
/// The list is **parallel** to [`FILES_QUEUE_BUTTONS`]: the same four
/// buttons, in the same order — the first list says what they **do** and this
/// one says what they are **called**. The CLI's parity walk reads this list,
/// so a button of the queue that the walk never saw is a button with no CLI
/// answer.
pub const FILES_QUEUE_BUTTON_KEYS: [&str; 10] = [
    "transfer-queue.pause",
    "transfer-queue.resume",
    // The **scope** is in the word: the button stops **the chosen row**, and
    // a button that says only *Cancel* beside a *Cancel all* asks the person
    // to know which is which.
    "transfer-queue.cancel-selected",
    "transfer-queue.cancel-all",
    "transfer-queue.move-up",
    "transfer-queue.move-down",
    "transfer-queue.speed-limit",
    "transfer-queue.pause-all",
    "transfer-queue.resume-all",
    "transfer-queue.when-done",
];

/// The **icons** the queue's four buttons wear — 16 px, in the queue's own
/// header row.
///
/// The list is **parallel** to [`FILES_QUEUE_BUTTONS`] ✓ — the same four
/// buttons in the same order ✓.
pub const FILES_QUEUE_BUTTON_ICONS: [&str; 10] = [
    "transfers_pause",
    "transfers_resume",
    "close",
    "files_delete",
    "transfers_move_up",
    "transfers_move_down",
    // The four that wear their word instead of an icon.
    "",
    "",
    "",
    "",
];

/// The **answers** a row's question offers — the catalogue's keys.
pub const FILES_ANSWER_KEYS: [&str; 3] = [
    "transfer-queue.overwrite",
    "transfer-queue.skip",
    "transfer-queue.rename",
];

/// The **answer buttons** of one question.
///
/// The answers are drawn **in the row** that asks: the
/// answer is given in the row, and a question in a dialog would be a
/// question about a row the person is not looking at.
#[derive(Debug, Clone, PartialEq)]
pub struct FilesAnswers {
    /// The row that asks.
    pub id: u64,
    /// The answer each button carries, and the button's own band.
    pub buttons: Vec<(crate::transfer_queue::ConflictAnswer, Band)>,
    pub apply_all: Band,
    pub apply_all_selected: bool,
}

/// How far a queue row's text stands from the row's left edge: the selection
/// bar (3 px) and a unit of air, so the plate, the bar and the ring never
/// touch a glyph.
pub fn queue_text_inset(cfg: &ChromeConfig) -> f32 {
    (3.0 * cfg.scale).round().max(1.0) + cfg.units(1.0)
}

/// The queue table's seven data columns, by the name each is remembered under
/// (the pane kind `queue` of the state file). The eighth column, **Actions**,
/// has a fixed width and is not remembered.
pub const QUEUE_COL_KEYS: [&str; 7] = [
    "operation",
    "source",
    "destination",
    "transferred",
    "speed",
    "eta",
    "progress",
];

/// The queue table's remembered widths as the state file keeps them: by
/// column name, with a column that has no width of its own left out.
pub fn queue_widths_to_map(widths: &[u32]) -> std::collections::BTreeMap<String, u32> {
    QUEUE_COL_KEYS
        .iter()
        .enumerate()
        .filter_map(|(i, key)| {
            widths
                .get(i)
                .copied()
                .filter(|w| *w > 0)
                .map(|w| ((*key).to_string(), w))
        })
        .collect()
}

/// The state file's widths back as one entry per data column (`0` = none).
pub fn queue_widths_from_map(map: &std::collections::BTreeMap<String, u32>) -> Vec<u32> {
    QUEUE_COL_KEYS
        .iter()
        .map(|key| map.get(*key).copied().unwrap_or(0))
        .collect()
}

/// The catalogue key of each data column's title.
pub const QUEUE_COL_TITLES: [&str; 7] = [
    "transfer-queue.col-operation",
    "transfer-queue.col-source",
    "transfer-queue.col-destination",
    "transfer-queue.col-transferred",
    "transfer-queue.col-speed",
    "transfer-queue.col-eta",
    "transfer-queue.col-progress",
];

/// The least each data column can be dragged to, at scale 1. The Progress
/// column holds a bar of at least 80 px and its percentage.
const QUEUE_COL_MIN: [f32; 7] = [64.0, 120.0, 120.0, 90.0, 60.0, 60.0, 140.0];

/// The width each data column starts with at scale 1; `0` is a column that
/// shares the spare width (Source and Destination, equally).
const QUEUE_COL_DEFAULT: [f32; 7] = [80.0, 0.0, 0.0, 120.0, 80.0, 80.0, 240.0];

/// The side of an icon button in a queue row (WCAG 2.5.8: at least 24 px).
pub fn queue_action_side(cfg: &ChromeConfig) -> f32 {
    24.0 * cfg.scale
}

/// The gap between two icon buttons of a row.
pub fn queue_action_gap(cfg: &ChromeConfig) -> f32 {
    2.0 * cfg.scale
}

/// The air round the buttons inside the Actions column.
pub fn queue_action_pad(cfg: &ChromeConfig) -> f32 {
    4.0 * cfg.scale
}

/// The fixed width of the Actions column: room for the three buttons a failed
/// transfer carries.
pub fn queue_actions_width(cfg: &ChromeConfig) -> f32 {
    3.0 * queue_action_side(cfg) + 2.0 * queue_action_gap(cfg) + 2.0 * queue_action_pad(cfg)
}

/// The least each data column can be dragged to **without measuring**, at
/// this scale (the floors of [`queue_col_mins`]).
pub fn queue_floor_mins(scale: f32) -> [f32; 7] {
    QUEUE_COL_MIN.map(|m| m * scale)
}

/// The least width of each data column: the floor, and for the numeric
/// columns and the Operation also the widest value the cell can hold and the
/// heading — a number or a heading is never elided.
pub fn queue_col_mins(cfg: &ChromeConfig, m: &Measurer<'_>) -> [f32; 7] {
    let mut mins = queue_floor_mins(cfg.scale);
    let transferred = emuterra_session::tr!(
        "transfer-queue.progress-unit",
        "done" => "999.9",
        "total" => "999.9",
        "unit" => "GiB"
    );
    let widest: [String; 6] = [
        // The longer of the two operations; the chevron's room is added below.
        [
            emuterra_session::tr!("transfer-queue.op-upload"),
            emuterra_session::tr!("transfer-queue.op-download"),
        ]
        .into_iter()
        .max_by(|a, b| m.width(a).total_cmp(&m.width(b)))
        .unwrap_or_default(),
        String::new(),
        String::new(),
        transferred,
        crate::transfer_queue::rate_text(999 * 1024 * 1024 + 900 * 1024),
        // The minute form is longer than the hour form in some languages.
        [59, 59 * 60, 99 * 3600]
            .map(crate::transfer_queue::eta_label)
            .into_iter()
            .max_by(|a, b| m.width(a).total_cmp(&m.width(b)))
            .unwrap_or_default(),
    ];
    for i in [0usize, 3, 4, 5] {
        let title = m.width(&emuterra_session::tr!(QUEUE_COL_TITLES[i]));
        let mark = if i == 0 { queue_chevron_room(cfg) } else { 0.0 };
        let need =
            (m.width(&widest[i]) + mark).max(title) + queue_cell_lead(cfg, i) + cfg.units(1.0);
        mins[i] = mins[i].max(need.ceil());
    }
    mins
}

/// The widths of the queue table's seven data columns for a table `total`
/// wide (the Actions column is carved off first).
///
/// A remembered width (never below the column's minimum) is the width; a column
/// with a default keeps it; Source and Destination share what is left. When
/// the columns together are wider than the table, **Source and Destination
/// give way first** (they are cut in the middle), down to their minimum; then
/// the other columns the person did not set, then the ones they did, each in
/// proportion to the room above its minimum. If the minimums still do not fit,
/// Source and Destination go below theirs, and only then is every column scaled.
pub fn queue_column_widths(
    total: f32,
    actions: f32,
    scale: f32,
    remembered: &[u32],
    mins: &[f32; 7],
) -> [f32; 7] {
    let avail = (total - actions).max(0.0);
    let mut w = [0.0f32; 7];
    let mut auto: Vec<usize> = Vec::new();
    for (i, slot) in w.iter_mut().enumerate() {
        let r = remembered.get(i).copied().unwrap_or(0) as f32;
        if r > 0.0 {
            *slot = r.max(mins[i]);
        } else if QUEUE_COL_DEFAULT[i] > 0.0 {
            *slot = (QUEUE_COL_DEFAULT[i] * scale).max(mins[i]);
        } else {
            auto.push(i);
        }
    }
    if !auto.is_empty() {
        let spare = avail - w.iter().sum::<f32>();
        let each = (spare / auto.len() as f32).floor();
        let mut given = 0.0;
        for (n, i) in auto.iter().enumerate() {
            let want = if n + 1 == auto.len() {
                spare - given
            } else {
                each
            };
            w[*i] = want.max(mins[*i]);
            given += w[*i];
        }
    }
    let pinned = |i: usize| remembered.get(i).copied().unwrap_or(0) > 0;
    let path = |i: usize| i == 1 || i == 2;
    // Take `excess` from the columns of one group, in proportion to the room
    // each has above `floor(i)`.
    let take_from =
        |w: &mut [f32; 7], group: &dyn Fn(usize) -> bool, floor: &dyn Fn(usize) -> f32| {
            let excess = w.iter().sum::<f32>() - avail;
            if excess <= 0.0 {
                return;
            }
            let room: f32 = (0..7)
                .filter(|i| group(*i))
                .map(|i| (w[i] - floor(i)).max(0.0))
                .sum();
            if room <= 0.0 {
                return;
            }
            let take = excess.min(room);
            for (i, slot) in w.iter_mut().enumerate() {
                if group(i) {
                    *slot -= take * (*slot - floor(i)).max(0.0) / room;
                }
            }
        };
    let own = |i: usize| mins[i];
    take_from(&mut w, &|i| path(i) && !pinned(i), &own);
    take_from(&mut w, &|i| !path(i) && i != 6 && !pinned(i), &own);
    take_from(&mut w, &|i| i == 6 && !pinned(i), &own);
    take_from(&mut w, &|i| pinned(i), &own);
    // The minimums do not fit: the paths go lower, down to a stub.
    let stub = |_: usize| 40.0 * scale;
    take_from(&mut w, &|i| path(i), &stub);
    let sum: f32 = w.iter().sum();
    if sum > avail {
        let total_w: f32 = sum;
        for slot in w.iter_mut() {
            *slot *= if total_w > 0.0 { avail / total_w } else { 0.0 };
        }
    }
    w
}

/// The words of one queue row, as the table's cells show them. The painter
/// and the fit-to-content measure read the same text.
pub struct QueueCells {
    pub operation: String,
    /// For a batch's first row, whether its files are shown under it.
    pub disclosure: Option<bool>,
    pub source: String,
    pub destination: String,
    pub transferred: String,
    pub speed: String,
    pub eta: String,
    /// The bytes done and total (a batch's files added up).
    pub done: u64,
    pub total: u64,
    /// Whether the transfer is moving bytes now.
    pub moving: bool,
}

/// The cells of `row`.
pub fn queue_cells(
    page: &crate::transfer_queue::FilesPage,
    row: &crate::transfer_queue::QueueRow,
) -> QueueCells {
    let details = row.details.clone().unwrap_or_default();
    let batch = details.file_count > Some(1) && details.group == Some(row.id);
    let (done, total) = if batch {
        page.queue
            .iter()
            .filter(|other| other.details.as_ref().and_then(|d| d.group) == Some(row.id))
            .fold((0u64, 0u64), |(d, t), other| {
                (d + other.done, t + other.total)
            })
    } else {
        (row.done, row.total)
    };
    let operation = match details.upload {
        Some(true) => emuterra_session::tr!("transfer-queue.op-upload"),
        Some(false) => emuterra_session::tr!("transfer-queue.op-download"),
        None => String::new(),
    };
    let source = if batch {
        emuterra_session::tr!(
            "transfer-queue.batch-files",
            "count" => &details.file_count.unwrap_or(0).to_string()
        )
    } else if details.source.is_empty() {
        row.name.clone()
    } else {
        details.source.clone()
    };
    let destination = if batch {
        String::new()
    } else {
        details.destination.clone()
    };
    let transferred = {
        let (d, t, unit) = crate::transfer_queue::format_progress_pair(done, total);
        emuterra_session::tr!(
            "transfer-queue.progress-unit",
            "done" => &d,
            "total" => &t,
            "unit" => unit
        )
    };
    let moving = matches!(
        row.state,
        crate::transfer_queue::QueueState::Running | crate::transfer_queue::QueueState::Verifying
    );
    let speed = if moving && details.speed_bps > 0 {
        crate::transfer_queue::rate_text(details.speed_bps)
    } else {
        String::new()
    };
    let eta = match details.eta_seconds {
        Some(seconds) if moving => crate::transfer_queue::eta_label(seconds),
        _ => String::new(),
    };
    QueueCells {
        operation,
        disclosure: batch.then(|| page.queue_open.contains(&row.id)),
        source,
        destination,
        transferred,
        speed,
        eta,
        done,
        total,
        moving,
    }
}

/// The icon a row's button wears (names in the icon manifest).
pub fn row_action_icon(action: crate::chrome::RowAction) -> &'static str {
    use crate::chrome::RowAction as A;
    match action {
        A::Pause => "transfers_pause",
        A::Resume => "transfers_resume",
        A::Cancel => "close",
        A::Retry | A::Restart => "sftp_refresh",
        A::Details => "info",
        A::Remove => "files_delete",
        A::ClearDone => "",
    }
}

/// Whether a row's progress cell draws a bar: a transfer that has bytes to
/// count and is moving, paused or done.
pub fn queue_row_has_bar(state: crate::transfer_queue::QueueState, total: u64) -> bool {
    use crate::transfer_queue::QueueState as S;
    total > 0 && matches!(state, S::Running | S::Verifying | S::Paused | S::Done)
}

/// Whether the state word ("paused", "failed", "done"...) is written beside
/// the bar. A moving transfer needs none.
pub fn queue_row_has_word(state: crate::transfer_queue::QueueState) -> bool {
    !matches!(
        state,
        crate::transfer_queue::QueueState::Running | crate::transfer_queue::QueueState::Verifying
    )
}

/// The gap between the bar, the percentage and the state word.
pub fn queue_progress_gap(cfg: &ChromeConfig) -> f32 {
    cfg.units(1.0)
}

/// The width of the widest state word: the place every row reserves for it.
pub fn queue_state_word_width(m: &Measurer<'_>) -> f32 {
    use crate::transfer_queue::QueueState as S;
    [S::Queued, S::Paused, S::Done, S::Failed, S::Cancelled]
        .iter()
        .map(|state| m.width(&state.label()))
        .fold(0.0, f32::max)
}

/// How far a cell's text stands from its column's left edge: the selection
/// bar's inset in the first column, a unit of air in the others.
pub fn queue_cell_lead(cfg: &ChromeConfig, index: usize) -> f32 {
    if index == 0 {
        queue_text_inset(cfg)
    } else {
        cfg.units(1.0)
    }
}

/// The side of a batch's chevron, and the room it takes before the words.
fn queue_chevron_side(cfg: &ChromeConfig) -> f32 {
    10.0 * cfg.scale
}

fn queue_chevron_room(cfg: &ChromeConfig) -> f32 {
    queue_chevron_side(cfg) + cfg.units(0.5)
}

/// The buttons a transfer row carries in its state.
pub fn row_action_set(
    state: crate::transfer_queue::QueueState,
) -> &'static [crate::chrome::RowAction] {
    use crate::chrome::RowAction as A;
    use crate::transfer_queue::QueueState as S;
    match state {
        S::Running | S::Queued | S::Verifying => &[A::Pause, A::Cancel],
        S::Paused => &[A::Resume, A::Cancel],
        S::Failed => &[A::Retry, A::Details, A::Remove],
        // Cancelled is over: it is started again from the beginning (the
        // cancel threw the part file away) or removed, never "resumed".
        S::Cancelled => &[A::Restart, A::Remove],
        S::Done => &[],
    }
}

/// One entry of the command bar: the key it shows, its word, the tool it
/// runs (`None` for an entry that comes in a later part) and whether it needs
/// the remote pane.
pub struct CommandEntry {
    /// The key the button shows, as the program binds it by default.
    pub key: &'static str,
    /// The catalogue key of the word.
    pub label: &'static str,
    /// What it runs.
    pub tool: Option<FilesPageTool>,
    /// Whether the entry acts across the two panes and so needs the remote one.
    pub needs_remote: bool,
}

/// The command bar, in the order of Commander programs: the pane commands on
/// the left, *Synchronize…* and *Compare…* at the right (`right_from` is the
/// first of those).
pub const COMMAND_BAR: [CommandEntry; 9] = [
    CommandEntry {
        key: "F2",
        label: "files-command.rename",
        tool: Some(FilesPageTool::Rename),
        needs_remote: false,
    },
    CommandEntry {
        key: "F4",
        label: "files-command.edit",
        tool: Some(FilesPageTool::Edit),
        needs_remote: false,
    },
    CommandEntry {
        key: "F5",
        label: "files-command.copy",
        tool: Some(FilesPageTool::Copy),
        needs_remote: true,
    },
    CommandEntry {
        key: "F6",
        label: "files-command.move",
        tool: Some(FilesPageTool::Move),
        needs_remote: false,
    },
    CommandEntry {
        key: "F7",
        label: "files-command.new-folder",
        tool: Some(FilesPageTool::NewFolder),
        needs_remote: false,
    },
    CommandEntry {
        key: "F8",
        label: "files-command.delete",
        tool: Some(FilesPageTool::Delete),
        needs_remote: false,
    },
    CommandEntry {
        key: "Alt+Enter",
        label: "files-command.properties",
        tool: Some(FilesPageTool::Properties),
        needs_remote: false,
    },
    CommandEntry {
        key: "",
        label: "files-command.synchronize",
        tool: Some(FilesPageTool::Sync),
        needs_remote: true,
    },
    CommandEntry {
        key: "Shift+F2",
        label: "files-command.compare",
        tool: Some(FilesPageTool::Compare),
        needs_remote: true,
    },
];

/// The first command-bar entry that stands at the right edge.
pub const COMMAND_BAR_RIGHT_FROM: usize = 7;

/// The text of one command-bar button: the key and the word.
pub fn command_text(entry: &CommandEntry) -> String {
    if entry.key.is_empty() {
        emuterra_session::tr!(entry.label)
    } else {
        format!("{} {}", entry.key, emuterra_session::tr!(entry.label))
    }
}

/// The word of an entry alone, for a bar too narrow for the keys (they stay
/// in the tooltip).
pub fn command_word(entry: &CommandEntry) -> String {
    emuterra_session::tr!(entry.label)
}

/// Why a command-bar entry cannot act now, or `None` when it can.
pub fn command_disabled_reason(entry: &CommandEntry, remote_available: bool) -> Option<String> {
    if entry.tool.is_none() {
        return Some(emuterra_session::tr!("files-command.later-part"));
    }
    if entry.needs_remote && !remote_available {
        return Some(emuterra_session::tr!("file-ops.no-remote"));
    }
    None
}

/// The page's queue rows that are shown: a batch is one row until it is
/// opened, and its other files follow it when it is.
pub fn queue_visible_rows(
    rows: &[crate::transfer_queue::QueueRow],
    open: &std::collections::BTreeSet<u64>,
) -> Vec<usize> {
    rows.iter()
        .enumerate()
        .filter(
            |(_, row)| match row.details.as_ref().and_then(|d| d.group) {
                Some(group) if row.details.as_ref().and_then(|d| d.file_count) > Some(1) => {
                    row.id == group || open.contains(&group)
                }
                _ => true,
            },
        )
        .map(|(index, _)| index)
        .collect()
}

// ── The page's close control ─────────────────────────────

/// The page's **close control** — the `✕` at the right end of a page's header.
///
/// The **same** `✕` the window's tab carries: a page is
/// left the way a tab is left, and the two are the same act.
///
/// ## Why the band and not the mark
///
/// The band is **one** answer for the painter **and** the hit map: a `✕` drawn
/// in one place and clicked in another is a control that does nothing, and no
/// screenshot shows it.
///
/// ## Why the header and not the page's corner
///
/// Because the header is the page's **own** line: the line that says what the
/// page is. The `✕` sits at its right end, the way the tab's own cross sits at
/// the tab's right end, and every container places it in the header **it**
/// has — the list page's summary line, the Settings and the Help pages'
/// search line, the Files page's path line.
///
/// ## Why the band is the **whole line** and not a square
///
/// Because the Settings page's own rule says every distance inside the page is
/// a whole number of the grid: the band's **width** is snapped to the grid and
/// its **height** is the line's own, so its `y` and its `h` cannot drift off
/// the grid either.
///
/// The **band** is the tab cross's own hit size (`TAB_CLOSE_HIT_R` around its
/// centre) and the **mark** is the tab cross's own icon
/// (`ui.small_icon_px`), so the two are the same mark.
pub fn page_close_band(header: &Band, cfg: &ChromeConfig) -> Band {
    let side = on_grid(TAB_CLOSE_HIT_R * 2.0, cfg)
        .max(cfg.spacing_unit)
        .min(header.w.max(1.0));
    Band::at(header.x + header.w - side, header.y, side, header.h)
}

/// The page's **close control**'s name — the catalogue's word for *Close*.
///
/// The cross is an **icon** and not a word, so the window draws no text for
/// it — but a screen reader reads its **name**, and the name is the
/// catalogue's, so the reader says the same thing the cross means.
pub fn page_close_label() -> String {
    emuterra_session::tr!("button-close")
}

/// Draws the page's **close control** — the window's own `✕`.
///
/// The **same icon** the tab's cross is, at the **same size** — the band is
/// the header's line (and on the grid), and the mark is the tab cross's own,
/// centred in it. The **danger** plate on its own hover is the tab cross's
/// answer too: the only red in the window is the button a person is about to
/// press.
pub fn paint_page_close(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    band: &Band,
    icons: crate::icons::IconResolver<'_>,
    state: &ChromeState<'_>,
) {
    // The **mark** is the tab cross's own: the same icon and the same size
    // (`ui.small_icon_px`), centred in the band.
    let edge = cfg.small_icon_px.min(band.w);
    let x = band.x + (band.w - edge) * 0.5;
    let y = band.y + (band.h - edge) * 0.5;
    if state.hovered == Some(Hit::PageClose) {
        c.rects
            .push(Rect::solid(x, y, edge, edge, cfg.danger).rounded(cfg.corner_radius));
    }
    icon_quad(c, icons, crate::icons::IconId("close"), x, y, edge);
}

/// The **Files page**, as the painter reads it.
///
/// Borrowed for the reason [`ChromeState::settings_page`] is: the page is
/// rebuilt every frame from the window's own state, and the painter must not
/// show a page the window does not believe in.
#[derive(Debug, Clone, PartialEq)]
pub struct FilesPageView<'a> {
    /// The open drop-down or menu of the page, if one is.
    pub float: Option<&'a crate::path_box::FloatList>,
    /// The page's own content.
    pub page: &'a crate::transfer_queue::FilesPage,
    /// The page's geometry — measured **once** per frame, so the painter and
    /// the click map cannot disagree about where a row is.
    pub layout: &'a FilesPageLayout,
}

/// The **Files page**'s geometry.
///
/// One function, for the painter **and** the click map: a button drawn at one
/// place and clicked at another is a button that does nothing, and no
/// screenshot shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct FilesPageLayout {
    /// The page's whole area — the terminal band.
    pub page: Band,
    /// The page's **pane headers and tool strips** at the top of the page.
    pub tools: Band,
    /// The Local pane's tool strip.
    pub local_tools: Band,
    /// The Remote pane's tool strip.
    pub remote_tools: Band,
    /// The Local pane's full frame, including its title, path and tools.
    pub local_panel: Band,
    /// The Remote pane's full frame, including its title, path and tools.
    pub remote_panel: Band,
    /// One Local button's band, in [`FILES_PAGE_TOOLS`] order.
    pub local_tool_buttons: Vec<Band>,
    /// One Remote button's band, in [`FILES_PAGE_TOOLS`] order.
    pub remote_tool_buttons: Vec<Band>,
    /// The keyboard focused pane's tool bands, in [`FILES_PAGE_TOOLS`] order.
    pub tool_buttons: Vec<Band>,
    /// The local pane's **path bar**: the label and the editable field.
    pub local_path: Band,
    /// The remote pane's **path bar**.
    pub remote_path: Band,
    /// The small *Local* label at the bar's left.
    pub local_label: Band,
    /// The small *Remote* label.
    pub remote_label: Band,
    /// The local path's editable field.
    pub local_field: Band,
    /// The remote path's editable field.
    pub remote_field: Band,
    /// The page's **close control** — the `✕` at the toolbar's right end.
    pub close: Band,
    /// The local pane's list area (heading, rows and its scrollbar).
    pub local: Band,
    /// The remote pane's list area.
    pub remote: Band,
    /// The local list's scrollbar track.
    pub local_bar: Band,
    /// The line **under** the local pane's rows: always reserved.
    pub local_status: Band,
    /// The remote pane's failed-listing block, laid out in the rows' place.
    pub remote_block: Option<StateBlockLayout>,
    /// The Cancel of a slow remote listing, in the status line.
    pub remote_cancel: Option<Band>,
    /// The line under the remote pane's rows: always reserved, so *Still
    /// waiting for host* and its Cancel move nothing.
    pub remote_status: Band,
    /// The remote list's scrollbar track.
    pub remote_bar: Band,
    /// The first local row that is shown (the pane's own scroll, clamped).
    pub local_first: usize,
    /// How many local rows fit **above the Transfers area**.
    pub local_shown: usize,
    /// The first remote row that is shown.
    pub remote_first: usize,
    /// How many remote rows fit.
    pub remote_shown: usize,
    /// The **Transfers** area at the foot — **always there**.
    pub transfers: Band,
    /// The Transfers area's heading.
    pub transfers_heading: Band,
    /// The **offer**'s line — the page's own bar.
    ///
    /// Its own line and always there: the area's height does not depend on
    /// whether there is an offer, so the panes do not jump when the window
    /// finds something to offer.
    pub offer: Band,
    /// One band per resumable journal task shown in the offer.
    pub offer_rows: Vec<Band>,
    /// The overflow note for offers beyond the visible rows.
    pub offer_more: Band,
    /// The queue's rows area.
    pub queue: Band,
    /// One band per **shown** queue row, starting at [`Self::queue_first`].
    pub queue_rows: Vec<Band>,
    /// The first queue row that is shown.
    pub queue_first: usize,
    /// The queue's scrollbar track.
    pub queue_bar: Band,
    /// The local pane's column headings.
    pub local_headers: Vec<String>,
    /// The remote pane's column headings.
    pub remote_headers: Vec<String>,
    /// The aggregate line under the queue.
    pub aggregate: Band,
    /// The **local** pane's empty state's action - a button, not a line of
    /// text.
    pub local_empty_action: Option<Band>,
    /// The **remote** pane's empty state's action.
    pub remote_empty_action: Option<Band>,
    /// The queue's own buttons, in [`FILES_QUEUE_BUTTONS`] order.
    pub queue_buttons: Vec<Band>,
    /// The **answers** each question's row carries, in the questions' order.
    pub answers: Vec<FilesAnswers>,
    /// The buttons **in** the queue's rows, and the dock's *Clear done*.
    pub row_actions: Vec<(u64, crate::chrome::RowAction, Band)>,
    /// The page's last row: the command bar.
    pub command_bar: Band,
    /// The command bar's buttons: the index into [`COMMAND_BAR`] and its band.
    pub command_buttons: Vec<(usize, Band)>,
    /// Whether the buttons show their keys (the bar was wide enough).
    pub command_keys: bool,
    /// The 4 px splitter between the panes.
    pub splitter: Band,
    /// The queue table's top edge, the handle of its height.
    pub grip: Band,
    /// The queue table's header row.
    pub queue_header: Band,
    /// The queue table's columns as `(x, width)`: Operation, Source,
    /// Destination, Transferred, Speed, Time left, Progress, then the fixed
    /// Actions column.
    pub queue_cols: Vec<(f32, f32)>,
    /// The least width of each data column (numbers and headings whole).
    pub queue_mins: Vec<f32>,
    /// The indexes of the page's queue rows that are shown (a closed batch
    /// hides its files): the table's rows are these, in order.
    pub queue_visible: Vec<usize>,
    /// The local pane's columns — **Name · Size · Modified · Type**, the Name
    /// column taking what the other three leave of the pane's own width.
    pub local_columns: widgets::ListView,
    /// The remote pane's columns.
    pub remote_columns: widgets::ListView,
}
impl FilesPageLayout {
    /// The band of one **shown** row of a pane, or `None` when the row is
    /// scrolled out of the pane's band.
    ///
    /// The one answer for the painter and the hit map: a row that is not in
    /// the band has no band, so it is neither drawn nor clickable.
    pub fn pane_row(&self, side: crate::transfer_queue::PaneSide, index: usize) -> Option<Band> {
        let (area, columns, first, shown, bar) = match side {
            crate::transfer_queue::PaneSide::Local => (
                self.local,
                &self.local_columns,
                self.local_first,
                self.local_shown,
                self.local_bar,
            ),
            crate::transfer_queue::PaneSide::Remote => (
                self.remote,
                &self.remote_columns,
                self.remote_first,
                self.remote_shown,
                self.remote_bar,
            ),
        };
        if index < first || index >= first + shown {
            return None;
        }
        let w = (area.w - bar.w).max(0.0);
        Some(Band::at(
            area.x,
            area.y + columns.header.h + columns.row_h * (index - first) as f32,
            w,
            columns.row_h,
        ))
    }
}

/// The mark of the column the listing is sorted by, **rising**.
const SORT_UP: &str = "\u{2191}";

/// The mark of the column the listing is sorted by, **falling**.
const SORT_DOWN: &str = "\u{2193}";

/// The **Name · Size · Modified · Type** columns of one pane.
///
/// The headings are the catalogue's and the cells are the model's own words —
/// and the **width** of a column is the width of its widest cell, which is
/// [`widgets::list_view`]'s one rule for every column.
pub fn files_page_columns<'a>(
    rows: &'a [crate::transfer_queue::FilesPageRow],
    cols: &[crate::sidebar_columns::Column],
) -> Vec<widgets::Column<'a>> {
    use crate::sidebar_columns::Column;
    cols.iter()
        .map(|column| widgets::Column {
            header: std::borrow::Cow::Owned(column.label()),
            cells: rows
                .iter()
                .map(|row| match column {
                    Column::Name => std::borrow::Cow::Borrowed(row.name.as_str()),
                    Column::Size => std::borrow::Cow::Borrowed(row.size.as_str()),
                    Column::Modified => std::borrow::Cow::Borrowed(row.modified.as_str()),
                    Column::Type => std::borrow::Cow::Owned(file_kind_label(row.kind)),
                    // The page's rows do not carry these two.
                    Column::Permissions | Column::Owner => std::borrow::Cow::Borrowed(""),
                })
                .collect(),
        })
        .collect()
}

/// The widest texts a column can hold, whatever the folder lists. The layout
/// measures them, so a column keeps its width while the list scrolls.
fn widest_forms(column: crate::sidebar_columns::Column) -> Vec<std::borrow::Cow<'static, str>> {
    use crate::file_pane::EntryKind;
    use crate::sidebar_columns::Column;
    match column {
        Column::Size => ["1023.8 B", "1023.8 KiB", "1023.8 MiB", "1023.8 GiB"]
            .map(std::borrow::Cow::Borrowed)
            .to_vec(),
        Column::Modified => vec!["0000-00-00".into()],
        Column::Type => [
            EntryKind::Directory,
            EntryKind::File,
            EntryKind::Symlink,
            EntryKind::Other,
        ]
        .map(|kind| file_kind_label(kind).into())
        .to_vec(),
        Column::Name | Column::Permissions | Column::Owner => Vec::new(),
    }
}

/// The width a column asks for at scale 1 before the content decides, and the
/// least it can be squeezed to.
fn page_column_widths(column: crate::sidebar_columns::Column) -> (f32, f32) {
    use crate::sidebar_columns::Column;
    match column {
        Column::Size => (78.0, 32.0),
        Column::Modified => (132.0, 48.0),
        Column::Type => (54.0, 42.0),
        Column::Permissions | Column::Owner => (80.0, 40.0),
        Column::Name => (0.0, 100.0),
    }
}

/// Wraps the Files page's labelled actions inside one pane's toolbar.
fn files_pane_tool_bands(
    x: f32,
    y: f32,
    slot_w: f32,
    row_h: f32,
    side: crate::transfer_queue::PaneSide,
) -> Vec<Band> {
    files_pane_toolbar(side)
        .into_iter()
        .enumerate()
        .map(|(index, _)| Band::at(x + index as f32 * slot_w, y, slot_w, row_h))
        .collect()
}

/// The localized value shown in the Files page's Type column.
fn file_kind_label(kind: crate::file_pane::EntryKind) -> String {
    let key = match kind {
        crate::file_pane::EntryKind::Directory => "file-ops.kind.directory",
        crate::file_pane::EntryKind::File => "file-ops.kind.file",
        crate::file_pane::EntryKind::Symlink => "file-ops.kind.symlink",
        crate::file_pane::EntryKind::Other => "file-ops.kind.other",
    };
    emuterra_session::tr!(key)
}

/// The width each data column of the queue table needs to show every cell
/// whole — what a double click on its separator asks for. It reads the whole
/// queue, so it is not part of the layout of a frame.
pub fn files_queue_fit(
    cfg: &ChromeConfig,
    m: &Measurer<'_>,
    page: &crate::transfer_queue::FilesPage,
) -> Vec<f32> {
    let inner = cfg.units(1.0);
    let mut fit: Vec<f32> = QUEUE_COL_TITLES
        .iter()
        .map(|key| m.width(&emuterra_session::tr!(key)) + inner)
        .collect();
    for row in page.queue.iter() {
        let cells = queue_cells(page, row);
        let texts = [
            &cells.operation,
            &cells.source,
            &cells.destination,
            &cells.transferred,
            &cells.speed,
            &cells.eta,
        ];
        for (i, text) in texts.iter().enumerate() {
            let mut lead = queue_cell_lead(cfg, i);
            if i == 0 && cells.disclosure.is_some() {
                lead += queue_chevron_room(cfg);
            }
            fit[i] = fit[i].max(m.width(text) + lead + inner);
        }
        let bar = if queue_row_has_bar(row.state, cells.total) {
            80.0 * cfg.scale
                + queue_progress_gap(cfg)
                + m.width("100 %")
                + queue_progress_gap(cfg)
                + queue_state_word_width(m)
        } else {
            m.width(&row.state.label())
        };
        fit[6] = fit[6].max(bar + inner + queue_cell_lead(cfg, 6));
    }
    fit
}

/// Lays the **Files page** out over the terminal band.
///
/// ## The shape
///
/// The two panes **side by side** with the pane's own toolbar **between**
/// them, the **path line** above each, and the **Transfers** area at the foot.
///
/// ## The foot is **always** there
///
/// Whatever the queue holds — an empty queue shows an **empty area**, not a
/// hidden one. A queue that appears only when something is
/// in it is a queue a person cannot look at to see that nothing is happening.
pub fn files_page_layout(
    full: Band,
    cfg: &ChromeConfig,
    m: &Measurer<'_>,
    page: &crate::transfer_queue::FilesPage,
) -> FilesPageLayout {
    let line = m.line_height();
    let pad = cfg.units(1.0);
    // --- the command bar: the page's last row, always there -----
    let command_h = crate::look::FormTokens::from(cfg).button_h + 2.0 * pad;
    let command_bar = Band::at(full.x, full.y + full.h - command_h, full.w, command_h);
    let terminal = Band::at(full.x, full.y, full.w, (full.h - command_h).max(0.0));
    // --- the foot: always there, at a fixed height ---------------------------
    let queue_lines = (page.queue_lines as usize).clamp(2, 30);
    // A queue row is a line **and** a unit of air: the row's own plate and
    // ring are drawn on its edge, and the text has to stand inside them.
    // At least tall enough for a 24 px icon button for a 24 px hit target.
    let queue_row_h = (line + cfg.units(1.0)).max(26.0 * cfg.scale);
    let offer_rows_count = page.offer_tasks.len().min(4);
    let offer_more_lines = usize::from(page.offer_tasks.len() > offer_rows_count);
    let offer_lines = if page.offer_tasks.is_empty() {
        1
    } else {
        2 + offer_rows_count + offer_more_lines
    };
    // One more line than before: the table's header row.
    let foot_lines = if page.offer_tasks.is_empty() {
        5 + queue_lines
    } else {
        3 + offer_lines + queue_lines + 1
    };
    // The dock is hidden while the queue and the offer are empty, and opens
    // with the first transfer (Files redesign, part 5).
    let foot_h = if page.queue.is_empty() && page.offer_tasks.is_empty() {
        0.0
    } else {
        (foot_lines as f32 * line + queue_lines as f32 * (queue_row_h - line))
            .min(terminal.h * 0.72)
    };
    let transfers = Band::at(
        terminal.x,
        terminal.y + terminal.h - foot_h,
        terminal.w,
        foot_h,
    );
    // The page's width is split **equally**; a gap of one unit between.
    // The splitter: 4 px wide, and the local pane's share is the person's.
    let split_gap = 4.0 * cfg.scale;
    let share = (page.split_permille as f32 / 1000.0).clamp(0.2, 0.8);
    let half_w = ((terminal.w - split_gap) * share).floor().max(0.0);
    // At an even split the halves are equal to the pixel, as they always were.
    let right_w = if page.split_permille == 500 {
        half_w
    } else {
        (terminal.w - split_gap - half_w).max(0.0)
    };
    let local_x = terminal.x;
    let remote_x = terminal.x + half_w + split_gap;
    // Each pane begins with its title and path in one header line.
    //
    // The header is **one row**: the pane's name, the **path field** and the
    // pane's **ghost icon toolbar**. The row is as tall as the token table's
    // **control height** (28 px), because a row of icon buttons is a row of
    // controls.
    let tokens = crate::look::FormTokens::from(cfg);
    let path_h = tokens.button_h;
    let paths_y = terminal.y;
    let local_word = emuterra_session::tr!("transfer-queue.local-label");
    let remote_word = emuterra_session::tr!("transfer-queue.remote-label");
    let label_w = m.width(&local_word).max(m.width(&remote_word)) + cfg.units(1.0);
    // The **toolbar's** own width: one slot per button, and the slot is the
    // control height wide (the icon is 16 px inside a 28 px button).
    let slot_w = tokens.button_h;
    let toolbar_w =
        slot_w * files_pane_toolbar(crate::transfer_queue::PaneSide::Local).len() as f32;
    // The **field's** own minimum: a path field that cannot show the alias and
    // the first part of the path is a field nobody can read, and the toolbar
    // is the thing that gives way.
    let field_min_w = 120.0 * cfg.scale;
    // Whether the pane's **row** holds the toolbar: the label, the field and
    // the seven buttons have to fit in the pane's half of the window.
    //
    // The remote pane also gives the page's close cross its width:
    // the toolbar ends **before** the cross, not under it.
    let close_w = on_grid(crate::chrome::tabs::TAB_CLOSE_HIT_R * 2.0, cfg) + tokens.button_gap;
    let row_fits =
        half_w.min(right_w) - pad * 2.0 - label_w - toolbar_w - close_w - field_min_w >= 0.0;
    let pane_header = |x0: f32, remote: bool| -> (Band, Band, Band) {
        let pane_w = if remote { right_w } else { half_w };
        let whole = Band::at(x0, paths_y, pane_w, path_h);
        let label = Band::at(x0 + pad, paths_y, label_w, path_h);
        let field_x = label.x + label.w;
        // The **close control's** own room: the page's cross stands at the
        // remote pane's right edge, and the pane's toolbar stands beside it -
        // so the field gives the cross its width and the toolbar its own
        // (the cross is 20 px wide on the grid, plus the gap).
        let close_reserve = if remote {
            on_grid(crate::chrome::tabs::TAB_CLOSE_HIT_R * 2.0, cfg) + tokens.button_gap
        } else {
            0.0
        };
        let toolbar_reserve = if row_fits { toolbar_w } else { 0.0 };
        let field = Band::at(
            field_x,
            paths_y,
            (x0 + pane_w - field_x - pad - close_reserve - toolbar_reserve).max(0.0),
            path_h,
        );
        (whole, label, field)
    };
    let (local_path, local_label, local_field) = pane_header(local_x, false);
    let (remote_path, remote_label, remote_field) = pane_header(remote_x, true);
    let close = page_close_band(&remote_path, cfg);
    // The toolbar's own row: the header's row when it fits, and a row **of
    // its own** when it does not — a pane too narrow for both puts the
    // buttons below the path, and the path keeps the room it needs.
    let tools_y = if row_fits { paths_y } else { paths_y + path_h };
    let tools_h = if row_fits { 0.0 } else { path_h };
    let control_y = tools_y + tools_h;
    let local_tool_buttons = files_pane_tool_bands(
        local_x + half_w - toolbar_w,
        tools_y,
        slot_w,
        path_h,
        crate::transfer_queue::PaneSide::Local,
    );
    let remote_tool_buttons = files_pane_tool_bands(
        remote_x + right_w - toolbar_w - if row_fits { close_w } else { 0.0 },
        tools_y,
        slot_w,
        path_h,
        crate::transfer_queue::PaneSide::Remote,
    );
    let local_tools = Band::at(local_x, tools_y, half_w, path_h);
    let remote_tools = Band::at(remote_x, tools_y, right_w, path_h);
    let tools = Band::at(terminal.x, tools_y, terminal.w, path_h);
    let tool_buttons = match page.focus {
        crate::transfer_queue::PaneSide::Local => local_tool_buttons.clone(),
        crate::transfer_queue::PaneSide::Remote => remote_tool_buttons.clone(),
    };
    // --- the panes, **above** the Transfers area ----------------------------
    // The panes start **directly** under the last strip: when the toolbar
    // shares the path's row, that row is `path_h` tall; when it has a row of
    // its own, `control_y` is already below it.
    let body_y = control_y
        + if row_fits {
            local_tools.h.max(remote_tools.h)
        } else {
            0.0
        };
    let full_body_h = (transfers.y - body_y).max(0.0);
    // The status line under each pane is **always** there (Files redesign,
    // part 2): a line that appears while a listing runs would move the rows.
    let status_h = line.min(full_body_h);
    let body_h = (full_body_h - status_h).max(0.0);
    let local = Band::at(local_x, body_y, half_w, body_h);
    let remote = Band::at(remote_x, body_y, right_w, body_h);
    let local_status = Band::at(local_x, body_y + body_h, half_w, status_h);
    let remote_status = Band::at(remote_x, body_y + body_h, right_w, status_h);
    let local_panel = Band::at(local_x, paths_y, half_w, transfers.y - paths_y);
    let remote_panel = Band::at(remote_x, paths_y, right_w, transfers.y - paths_y);
    let splitter = Band::at(
        local_x + half_w,
        paths_y,
        split_gap,
        (transfers.y - paths_y).max(0.0),
    );
    let bar_w = cfg.scrollbar_width.max(4.0);
    let columns_for = |rows: &[crate::transfer_queue::FilesPageRow],
                       widths: &[u32],
                       cols: &[crate::sidebar_columns::Column],
                       pane_w: f32|
     -> widgets::ListView {
        let mut shaped = files_page_columns(rows, cols);
        for (column, cells) in cols.iter().zip(&mut shaped) {
            cells.cells.extend(widest_forms(*column));
        }
        let mut view = widgets::list_view(m, cfg, &shaped);
        // The **remembered** widths: a column that was wide keeps that
        // width. The remembered width is a **minimum** — the content still
        // decides when it needs more room — and the **Name** column is not
        // one of them: it takes what the other three leave of the pane's
        // own width.
        let content = (pane_w - bar_w).max(0.0);
        let base: f32 = view.columns.iter().skip(1).map(|band| band.w).sum();
        let mut extra = 0.0f32;
        for (index, band) in view.columns.iter_mut().enumerate() {
            if index == 0 {
                continue;
            }
            let column = cols
                .get(index)
                .copied()
                .unwrap_or(crate::sidebar_columns::Column::Size);
            let (preferred, floor) = page_column_widths(column);
            let preferred_width = preferred * cfg.scale;
            let remembered = widths
                .get(index)
                .copied()
                .filter(|width| *width > 0)
                .unwrap_or(0) as f32;
            // A width the person **dragged** is the width, but never narrower
            // than the column's content: a fact is not cut. The
            // page also remembers the widths it drew, so a squeeze of one
            // frame must not become the width for good. With no width, the
            // content and the column's preferred width decide.
            let wanted = if remembered > 0.0 {
                remembered.max(floor * cfg.scale).max(band.w)
            } else {
                band.w.max(preferred_width)
            };
            // The pane's width is the budget: two remembered widths that do
            // not fit together are the ones that fit, and the content
            // decides the rest.
            if base + extra + (wanted - band.w) > content {
                continue;
            }
            extra += wanted - band.w;
            band.w = wanted;
        }
        // Keep a useful name cell in a narrow window. The fixed
        // metadata widths are the target at normal sizes; when those do
        // not fit, compact Type and Modified first, then Size.
        let name_min = 100.0 * cfg.scale;
        let other_room = (content - name_min).max(0.0);
        let mut excess =
            (view.columns.iter().skip(1).map(|b| b.w).sum::<f32>() - other_room).max(0.0);
        for index in (1..view.columns.len()).rev() {
            if excess <= 0.0 {
                break;
            }
            let minimum = cols
                .get(index)
                .copied()
                .map_or(32.0, |column| page_column_widths(column).1);
            if let Some(column) = view.columns.get_mut(index) {
                let floor = minimum * cfg.scale;
                let shrink = (column.w - floor).max(0.0).min(excess);
                column.w -= shrink;
                excess -= shrink;
            }
        }
        if excess > 0.0 {
            for column in view.columns.iter_mut().skip(1).rev() {
                if excess <= 0.0 {
                    break;
                }
                let shrink = column.w.min(excess);
                column.w -= shrink;
                excess -= shrink;
            }
        }
        // **Equal halves, and the Name takes the rest**: the other
        // columns keep their measured or remembered width and Name uses
        // what is left of the pane's own width.
        if !view.columns.is_empty() {
            let other_widths: Vec<f32> = view.columns.iter().skip(1).map(|b| b.w).collect();
            let name_w = (content - other_widths.iter().sum::<f32>()).max(0.0);
            let y = view.columns[0].y;
            let h = view.columns[0].h;
            view.columns[0] = Band::at(0.0, y, name_w, h);
            let mut x = name_w;
            for (column, width) in view.columns.iter_mut().skip(1).zip(other_widths) {
                *column = Band::at(x, y, width, h);
                x += width;
            }
            view.header = Band::at(0.0, view.header.y, content, view.header.h);
        }
        view
    };
    let compact_row = 22.0 * cfg.scale;
    let compact_columns = |mut view: widgets::ListView| {
        view.row_h = compact_row;
        view.header.h = compact_row;
        for column in &mut view.columns {
            column.h = compact_row;
        }
        view
    };
    let local_columns = compact_columns(columns_for(
        &page.local,
        &page.local_widths,
        &page.local_cols,
        half_w,
    ));
    let remote_columns = compact_columns(columns_for(
        &page.remote,
        &page.remote_widths,
        &page.remote_cols,
        right_w,
    ));
    let fit = |columns: &widgets::ListView, total: usize, scroll: usize| -> (usize, usize) {
        let room = (body_h - columns.header.h).max(0.0);
        let shown = if columns.row_h > 0.0 {
            (room / columns.row_h).floor() as usize
        } else {
            0
        };
        let first = scroll.min(total.saturating_sub(shown));
        (first, shown.min(total))
    };
    let (local_first, local_shown) = fit(&local_columns, page.local_total, page.local_scroll);
    let (remote_first, remote_shown) = fit(&remote_columns, page.remote_total, page.remote_scroll);
    let track = |area: Band, header_h: f32| {
        Band::at(
            area.x + area.w - bar_w,
            area.y + header_h,
            bar_w,
            (area.h - header_h).max(0.0),
        )
    };
    let local_bar = track(local, local_columns.header.h);
    let remote_bar = track(remote, remote_columns.header.h);
    // --- the panes' empty states: their own action's band ------------------
    // The action of an empty state is a **button**, so the layout measures
    // where it stands and the hit map and the painter read the same band.
    let empty_action = |area: Band, empty: Option<&crate::chrome::EmptyState>| -> Option<Band> {
        let empty = empty?;
        let action = empty.action.as_ref()?;
        let tokens = crate::look::FormTokens::from(cfg);
        let w = (m.width(action) + 2.0 * tokens.button_pad).max(tokens.button_min_w);
        Some(Band::at(
            area.x + (area.w - w) * 0.5,
            area.y + area.h - tokens.button_h - tokens.button_gap,
            w,
            tokens.button_h,
        ))
    };
    let remote_block = page.remote_fault.as_ref().map(|block| {
        let header_h = remote_columns.header.h;
        let rows_area = Band::at(
            remote.x,
            remote.y + header_h,
            remote.w,
            (remote.h - header_h).max(0.0),
        );
        state_block_layout(m, cfg, rows_area, block, page.remote_details_open)
    });
    let remote_cancel = (!page.remote_status.is_empty() && !remote_status.is_empty())
        .then(|| cancel_band(m, cfg, remote_status));
    let local_empty_action = empty_action(local, page.local_empty.as_ref());
    let remote_empty_action = empty_action(remote, page.remote_empty.as_ref());

    // --- the foot's parts: the heading, the rows and the aggregate line ------
    // The Transfers panel's **heading row**: the title on the left and the
    // queue's four ghost icon buttons at the right, on a row as tall as the
    // control height (28 px) so the buttons have their own room (WCAG 2.5.8:
    // a target is at least 24 px).
    //
    // And the panel's **padding**: 12 px inside the panel, so the title and
    // the totals line do not touch its border.
    let foot_pad = cfg.units(3.0);
    let transfers_heading = Band::at(
        transfers.x + foot_pad,
        transfers.y,
        transfers.w - 2.0 * foot_pad,
        tokens.button_h,
    );
    // Everything below the heading starts **under** the heading row - and the
    // heading row is as tall as the buttons on it (28 px), so a button and a
    // queue row never share a line.
    let offer = Band::at(
        transfers.x + foot_pad,
        transfers_heading.y + transfers_heading.h,
        (transfers.w - 2.0 * foot_pad).max(0.0),
        line,
    );
    let mut offer_y = offer.y + line;
    let offer_rows: Vec<Band> = (0..offer_rows_count)
        .map(|_| {
            let row = Band::at(
                transfers.x + foot_pad,
                offer_y,
                (transfers.w - 2.0 * foot_pad).max(0.0),
                line,
            );
            offer_y += line;
            row
        })
        .collect();
    let offer_more = if offer_more_lines > 0 {
        let row = Band::at(
            transfers.x + foot_pad,
            offer_y,
            (transfers.w - 2.0 * foot_pad).max(0.0),
            line,
        );
        offer_y += line;
        row
    } else {
        Band::at(transfers.x, transfers.y, 0.0, 0.0)
    };
    // The table's header row, under the offer and above the rows.
    let queue_header = Band::at(
        transfers.x + foot_pad,
        offer_y,
        (transfers.w - 2.0 * foot_pad).max(0.0),
        queue_row_h,
    );
    offer_y += queue_row_h;
    // One unit of air between the queue (or its empty state) and the totals
    // line, so the two do not crowd.
    let queue_h = (queue_lines as f32 * queue_row_h)
        .min((transfers.y + transfers.h - line - pad - cfg.units(1.0) - offer_y).max(0.0));
    let queue = Band::at(
        transfers.x + foot_pad,
        offer_y,
        (transfers.w - 2.0 * foot_pad - bar_w).max(0.0),
        queue_h,
    );
    // The **totals line** keeps the panel's own 12 px of padding, so it does
    // not touch the panel's border.
    let aggregate = Band::at(
        transfers.x + foot_pad,
        transfers.y + transfers.h - line - pad,
        (transfers.w - 2.0 * foot_pad).max(0.0),
        line,
    );
    // The queue's own buttons, right-aligned in the heading's row.
    //
    // They are **buttons**: a `Secondary` plate of the token's own height,
    // as wide as its own label and at least the token's minimum width — and,
    // when the row is too narrow for that, as wide as the label and eight
    // pixels of air on each side.
    let queue_visible = queue_visible_rows(&page.queue, &page.queue_open);
    let buttons: Vec<(&str, String)> = FILES_QUEUE_BUTTONS
        .iter()
        .map(|key| (*key, emuterra_session::tr!(queue_button_key(key))))
        .collect();
    let tokens = crate::look::FormTokens::from(cfg);
    // The queue's buttons are the token table's **control height** (28 px) -
    // and not a line: a button's target is at least 24 px (WCAG 2.5.8), and a
    // line is 14.
    let button_h = tokens.button_h;
    // The queue's own buttons are **ghost icon buttons** in the Transfers
    // area's header row — four 16 px icons at the right of the heading, and
    // the words in the tooltips. The six icon buttons are squares; the four
    // that open a menu or act on the whole queue wear their word.
    let mut widths: Vec<f32> = buttons
        .iter()
        .enumerate()
        .map(|(index, (_, label))| {
            if FILES_QUEUE_BUTTON_ICONS[index].is_empty() {
                (m.width(label) + 2.0 * tokens.inline_button_pad).max(tokens.inline_button_min_w)
            } else {
                tokens.button_h.min(transfers.w)
            }
        })
        .collect();
    // The words need room: beside the six icons they must leave the title
    // and *Clear done* theirs. On a page too narrow for that they are not
    // drawn (the same settings, `transfer.speed_limit_kib` and
    // `transfer.when_done`, hold their values), and the window can be wider.
    {
        let need: f32 = widths.iter().sum::<f32>()
            + tokens.button_gap * (widths.len() as f32 - 1.0).max(0.0)
            + 190.0 * cfg.scale;
        if need > transfers.w - 2.0 * foot_pad {
            for (index, w) in widths.iter_mut().enumerate() {
                if FILES_QUEUE_BUTTON_ICONS[index].is_empty() {
                    *w = 0.0;
                }
            }
        }
    }
    let shown_buttons = widths.iter().filter(|w| **w > 0.0).count() as f32;
    let button_w: f32 =
        widths.iter().sum::<f32>() + tokens.button_gap * (shown_buttons - 1.0).max(0.0);
    let mut queue_buttons = Vec::new();
    let mut bx = transfers.x + transfers.w - foot_pad - button_w;
    for (index, (_, _label)) in buttons.iter().enumerate() {
        let w = widths[index];
        queue_buttons.push(Band::at(bx, transfers_heading.y, w, button_h));
        if w > 0.0 {
            bx += w + tokens.button_gap;
        }
    }
    // **Only the rows that fit** the area: a row below the area's foot would
    // be painted over the aggregate line.
    let queue_fit = (queue.h / queue_row_h).floor() as usize;
    let queue_first = page
        .queue_scroll
        .min(queue_visible.len().saturating_sub(queue_fit));
    let queue_rows: Vec<Band> = (0..queue_fit.min(queue_visible.len()))
        .map(|index| {
            Band::at(
                queue.x,
                queue.y + queue_row_h * index as f32,
                queue.w,
                queue_row_h,
            )
        })
        .collect();
    let queue_bar = Band::at(queue.x + queue.w, queue.y, bar_w, queue.h);
    // The **answers** each question's row carries — drawn **in the row**, at
    // the row's right edge, because the answer is given in the row.
    let answers: Vec<FilesAnswers> = page
        .questions
        .iter()
        .filter_map(|question| {
            let row = page.queue.iter().position(|row| row.id == question.id)?;
            let vpos = queue_visible.iter().position(|index| *index == row)?;
            // A row that is over (cancelled, done, failed) asks nothing.
            if matches!(
                page.queue[row].state,
                crate::transfer_queue::QueueState::Cancelled
                    | crate::transfer_queue::QueueState::Done
                    | crate::transfer_queue::QueueState::Failed
            ) {
                return None;
            }
            let band = queue_rows.get(vpos.checked_sub(queue_first)?)?;
            let mut buttons = Vec::new();
            let mut ax = band.x + band.w;
            for answer in &question.answers {
                let label = conflict_answer_label(*answer);
                let w = m.width(&label) + 2.0 * pad;
                ax -= w;
                buttons.push((*answer, Band::at(ax, band.y, w, band.h)));
                ax -= cfg.units(0.5);
            }
            let apply_label = emuterra_session::tr!("transfer-queue.apply-all");
            let apply_w = m.width(&apply_label) + 2.0 * pad;
            ax -= apply_w;
            Some(FilesAnswers {
                id: question.id,
                buttons,
                apply_all: Band::at(ax, band.y, apply_w, band.h),
                apply_all_selected: question.apply_to_all,
            })
        })
        .collect();
    // The buttons **in** the rows (Files redesign, part 5): a running row can
    // be paused or cancelled, a paused one resumed or cancelled, a failed one
    // retried or explained. A row that asks a question has its answers
    // instead.
    let mut row_actions: Vec<(u64, crate::chrome::RowAction, Band)> = Vec::new();
    let actions_w = queue_actions_width(cfg);
    let actions_x = queue.x + (queue.w - actions_w).max(0.0);
    {
        use crate::chrome::RowAction as A;
        use crate::transfer_queue::QueueState as S;
        for (offset, band) in queue_rows.iter().enumerate() {
            let Some(row) = queue_visible
                .get(queue_first + offset)
                .and_then(|index| page.queue.get(*index))
            else {
                continue;
            };
            if answers.iter().any(|a| a.id == row.id) {
                continue;
            }
            let actions = row_action_set(row.state);
            let side = queue_action_side(cfg).min((band.h - 2.0).max(0.0));
            let mut ax = actions_x + queue_action_pad(cfg);
            for action in actions.iter() {
                row_actions.push((
                    row.id,
                    *action,
                    Band::at(ax, band.y + (band.h - side) * 0.5, side, side),
                ));
                ax += side + queue_action_gap(cfg);
            }
        }
        if page
            .queue
            .iter()
            .any(|row| matches!(row.state, S::Done | S::Cancelled))
        {
            let w = m.width(&A::ClearDone.label()) + 2.0 * pad;
            let right = queue_buttons
                .first()
                .map_or(transfers_heading.x + transfers_heading.w, |b| {
                    b.x - tokens.button_gap
                });
            row_actions.push((
                0,
                A::ClearDone,
                Band::at(right - w, transfers_heading.y, w, button_h),
            ));
        }
    }
    // --- the command bar's buttons ------------------------------------------
    let mut command_buttons: Vec<(usize, Band)> = Vec::new();
    let command_keys;
    {
        let h = tokens.button_h;
        let y = command_bar.y + (command_bar.h - h) * 0.5;
        // With the keys when they fit, with the words alone when they do not.
        let total = |text: &dyn Fn(&CommandEntry) -> String| -> f32 {
            COMMAND_BAR
                .iter()
                .map(|e| {
                    (m.width(&text(e)) + 2.0 * tokens.inline_button_pad)
                        .max(tokens.inline_button_min_w)
                        + tokens.button_gap
                })
                .sum::<f32>()
                + 2.0 * pad
        };
        let with_keys = total(&command_text) <= command_bar.w;
        command_keys = with_keys;
        let width_of = |entry: &CommandEntry| {
            let text = if with_keys {
                command_text(entry)
            } else {
                command_word(entry)
            };
            (m.width(&text) + 2.0 * tokens.inline_button_pad).max(tokens.inline_button_min_w)
        };
        let mut x = command_bar.x + pad;
        for (index, entry) in COMMAND_BAR.iter().enumerate().take(COMMAND_BAR_RIGHT_FROM) {
            let w = width_of(entry);
            command_buttons.push((index, Band::at(x, y, w, h)));
            x += w + tokens.button_gap;
        }
        let mut right = command_bar.x + command_bar.w - pad;
        for (index, entry) in COMMAND_BAR
            .iter()
            .enumerate()
            .skip(COMMAND_BAR_RIGHT_FROM)
            .rev()
        {
            let w = width_of(entry);
            right -= w;
            command_buttons.push((index, Band::at(right, y, w, h)));
            right -= tokens.button_gap;
        }
    }
    // A bar too narrow for every button keeps the ones that fit: a button
    // that would stand over another is not drawn and is no target.
    {
        let mut kept: Vec<(usize, Band)> = Vec::new();
        let mut order: Vec<(usize, Band)> = command_buttons.clone();
        order.sort_by(|a, b| a.1.x.total_cmp(&b.1.x));
        let mut edge = f32::MIN;
        for (index, band) in order {
            if band.x >= edge && band.x >= command_bar.x {
                edge = band.x + band.w;
                kept.push((index, band));
            }
        }
        // The left group wins an overlap: the right group is the one dropped,
        // *Compare* first.
        command_buttons = kept;
    }
    // --- the queue table's columns and the height handle ---------------------
    let grip = if transfers.h > 0.0 {
        // The heading's title end, left of the buttons: dragging it up makes
        // the table taller. It shares no pixel with the buttons or the panes.
        let mut right = queue_buttons
            .first()
            .map_or(transfers.x + transfers.w, |b| b.x);
        for (_, action, band) in &row_actions {
            if *action == crate::chrome::RowAction::ClearDone {
                right = right.min(band.x);
            }
        }
        Band::at(
            transfers.x,
            transfers.y,
            (right - transfers.x - cfg.units(0.5)).max(0.0),
            transfers_heading.h,
        )
    } else {
        Band::at(transfers.x, transfers.y, 0.0, 0.0)
    };
    // The seven data columns, then the fixed **Actions** column at the
    // table's right edge.
    let queue_mins = queue_col_mins(cfg, m);
    let data = queue_column_widths(
        queue.w,
        actions_w,
        cfg.scale,
        &page.queue_widths,
        &queue_mins,
    );
    let queue_cols: Vec<(f32, f32)> = {
        let mut x = queue.x;
        let mut cols: Vec<(f32, f32)> = data
            .iter()
            .map(|w| {
                let col = (x, *w);
                x += *w;
                col
            })
            .collect();
        cols.push((actions_x, actions_w.min(queue.w)));
        cols
    };
    FilesPageLayout {
        command_bar,
        command_buttons,
        command_keys,
        splitter,
        grip,
        queue_header,
        queue_cols,
        queue_mins: queue_mins.to_vec(),
        queue_visible,
        page: full,
        tools,
        local_tools,
        remote_tools,
        local_panel,
        remote_panel,
        local_tool_buttons,
        remote_tool_buttons,
        tool_buttons,
        local_path,
        remote_path,
        local_label,
        remote_label,
        local_field,
        remote_field,
        close,
        local,
        remote,
        local_bar,
        remote_bar,
        local_first,
        local_shown,
        remote_first,
        remote_shown,
        transfers,
        transfers_heading,
        offer,
        offer_rows,
        offer_more,
        queue,
        queue_rows,
        queue_first,
        queue_bar,
        local_headers: page.local_cols.iter().map(|c| c.label()).collect(),
        remote_headers: page.remote_cols.iter().map(|c| c.label()).collect(),
        aggregate,
        local_empty_action,
        remote_empty_action,
        local_status,
        remote_status,
        remote_block,
        remote_cancel,
        queue_buttons,
        answers,
        row_actions,
        local_columns,
        remote_columns,
    }
}

/// The indices of [`FILES_PAGE_TOOLS`] **after** which the toolbar leaves a
/// wider gap: after *Refresh*, after *Rename* and after *Sync*.
///
/// The four groups are the pane's own tools, the folder's own verbs, the
/// transfers between the panes and the **entry's** own actions.
pub const FILES_PAGE_TOOL_GROUP_ENDS: [usize; 3] = [1, 6, 9];

/// The **word** of one of the queue's own buttons — the catalogue's.
pub fn files_queue_button_label(key: &str) -> String {
    emuterra_session::tr!(queue_button_key(key))
}

/// The **word** of one of a question's answers — the catalogue's.
///
/// The three answers are **overwrite**, **skip** and **rename**, and the
/// words are the ones the panel's own buttons carry, so an answer here and
/// an answer there are one name for one thing.
pub fn conflict_answer_label(answer: crate::transfer_queue::ConflictAnswer) -> String {
    use crate::transfer_queue::ConflictAnswer as A;
    let index = match answer {
        A::Overwrite => 0,
        A::Skip => 1,
        A::Rename => 2,
        // The two answers the conflicts dialog adds have their own words.
        A::OverwriteIfNewer => return emuterra_session::tr!("conflict-dialog.replace-newer"),
        A::Resume => return emuterra_session::tr!("conflict-dialog.resume"),
    };
    emuterra_session::tr!(FILES_ANSWER_KEYS[index])
}

/// The catalogue's key for one of the queue's own buttons.
///
/// The two lists are **parallel** — [`FILES_QUEUE_BUTTONS`] says what the
/// buttons **do** and [`FILES_QUEUE_BUTTON_KEYS`] says what they are
/// **called** — so the word is the list's own and not a second spelling of it.
pub(super) fn queue_button_key(key: &str) -> &'static str {
    match FILES_QUEUE_BUTTONS.iter().position(|button| *button == key) {
        Some(index) => FILES_QUEUE_BUTTON_KEYS[index],
        // A key that is **not** one of the four: the queue's own word, which
        // is the closest thing to "a button of the queue".
        None => "transfer-queue.files",
    }
}

/// The **Files page**'s targets.
///
/// They are built from the **same** layout the painter draws, so the row that
/// is drawn and the row that is clicked are the same row.
pub(super) fn files_page_hits(view: &FilesPageView<'_>, cfg: &ChromeConfig) -> Vec<Spot> {
    use crate::transfer_queue::PaneSide;

    let layout = view.layout;
    let mut hits: Vec<Spot> = Vec::new();
    for (side, offset, rows) in [
        (PaneSide::Local, view.page.local_offset, &view.page.local),
        (PaneSide::Remote, view.page.remote_offset, &view.page.remote),
    ] {
        for index in offset..offset + rows.len() {
            // Only the rows **in the pane's band** are targets.
            if let Some(band) = layout.pane_row(side, index) {
                hits.push(Spot {
                    hit: Hit::FilesRow(side, index),
                    band,
                });
            }
        }
    }
    for (side, band) in [
        (PaneSide::Local, layout.local_field),
        (PaneSide::Remote, layout.remote_field),
    ] {
        // Without a remote side its box is disabled, like the toolbar.
        if !band.is_empty() && (side == PaneSide::Local || view.page.remote_available) {
            // The field's target ends where the arrow's begins: two targets
            // never share a pixel.
            let arrow = path_box_arrow(band, cfg);
            hits.push(Spot {
                hit: Hit::FilesPath(side),
                band: Band::at(band.x, band.y, (arrow.x - band.x).max(0.0), band.h),
            });
            hits.push(Spot {
                hit: Hit::FilesPathArrow(side),
                band: arrow,
            });
        }
    }
    // The column headers and the separators between them.
    for (side, area, columns) in [
        (PaneSide::Local, layout.local, &layout.local_columns),
        (PaneSide::Remote, layout.remote, &layout.remote_columns),
    ] {
        let count = columns.columns.len();
        let edge = 3.0 * cfg.scale;
        for (index, column) in columns.columns.iter().enumerate() {
            // The heading's target stops short of the separators on both
            // sides, which have targets of their own: nothing shares a pixel.
            let left = if index > 0 { edge } else { 0.0 };
            let right = if index + 1 < count { edge } else { 0.0 };
            hits.push(Spot {
                hit: Hit::FilesHeader(side, index),
                band: Band::at(
                    area.x + column.x + left,
                    area.y,
                    (column.w - left - right).max(0.0),
                    columns.header.h,
                ),
            });
            if index + 1 < count {
                hits.push(Spot {
                    hit: Hit::FilesColumnEdge(side, index),
                    band: Band::at(
                        area.x + column.x + column.w - edge,
                        area.y,
                        2.0 * edge,
                        columns.header.h,
                    ),
                });
            }
        }
    }
    for (side, buttons) in [
        (PaneSide::Local, &layout.local_tool_buttons),
        (PaneSide::Remote, &layout.remote_tool_buttons),
    ] {
        // The **remote** pane's toolbar is no target when the session has no
        // remote side: a button that acts on a pane that is not there is a
        // button that does nothing.
        if side == PaneSide::Remote && !view.page.remote_available {
            continue;
        }
        for (index, tool) in files_pane_toolbar(side).iter().enumerate() {
            if let Some(band) = buttons.get(index) {
                hits.push(Spot {
                    hit: Hit::FilesTool(side, *tool),
                    band: *band,
                });
            }
        }
    }
    // The splitter between the panes, and the command bar's buttons.
    hits.push(Spot {
        hit: Hit::FilesSplitter,
        band: layout.splitter,
    });
    for (index, band) in &layout.command_buttons {
        let entry = &COMMAND_BAR[*index];
        let tool = match (
            entry.tool,
            command_disabled_reason(entry, view.page.remote_available),
        ) {
            (Some(tool), None) => tool,
            _ => {
                hits.push(Spot {
                    hit: Hit::FilesCommandDisabled(*index),
                    band: *band,
                });
                continue;
            }
        };
        hits.push(Spot {
            hit: Hit::FilesTool(view.page.focus, tool),
            band: *band,
        });
    }
    // The panes' empty states' **action** — a button, and a target of its own.
    for (side, band) in [
        (PaneSide::Local, layout.local_empty_action),
        (PaneSide::Remote, layout.remote_empty_action),
    ] {
        if let Some(band) = band {
            hits.push(Spot {
                hit: Hit::FilesEmptyAction(side),
                band,
            });
        }
    }
    // The remote pane's failed listing: its buttons, and the slow listing's
    // Cancel — drawn from the same layout, so each is pressed where it is drawn.
    if let Some(laid) = &layout.remote_block {
        hits.extend(state_block_hits(
            laid,
            crate::file_state::StateSurface::PageRemote,
        ));
    }
    if let Some(band) = layout.remote_cancel {
        hits.push(Spot {
            hit: Hit::StateButton(
                crate::file_state::StateSurface::PageRemote,
                crate::file_state::StateButton::Cancel,
            ),
            band,
        });
    }
    // The dock is hidden while it has nothing to show: no targets either.
    if layout.transfers.h > 0.0 {
        if layout.grip.w > 0.0 {
            hits.push(Spot {
                hit: Hit::FilesQueueGrip,
                band: layout.grip,
            });
        }
        // The separators of the table's header: dragged to resize a column,
        // double-clicked to fit it.
        if layout.queue_header.h > 0.0 {
            let edge = 3.0 * cfg.scale;
            for index in 0..QUEUE_COL_KEYS.len() {
                let (x, w) = layout.queue_cols[index];
                hits.push(Spot {
                    hit: Hit::FilesQueueColumnEdge(index),
                    band: Band::at(
                        x + w - edge,
                        layout.queue_header.y,
                        2.0 * edge,
                        layout.queue_header.h,
                    ),
                });
            }
        }
        for (offset, band) in layout.queue_rows.iter().enumerate() {
            let Some(index) = layout
                .queue_visible
                .get(layout.queue_first + offset)
                .copied()
            else {
                continue;
            };
            if index < view.page.queue.len() {
                hits.push(Spot {
                    hit: Hit::FilesQueueRow(index),
                    band: *band,
                });
                // A batch's first row carries the disclosure triangle.
                if let Some(group) = view.page.queue[index]
                    .details
                    .as_ref()
                    .filter(|d| {
                        d.file_count > Some(1) && d.group == Some(view.page.queue[index].id)
                    })
                    .and_then(|d| d.group)
                {
                    hits.push(Spot {
                        hit: Hit::FilesQueueDisclosure(group),
                        band: Band::at(band.x, band.y, band.h.max(20.0 * cfg.scale), band.h),
                    });
                }
            }
        }
        for (index, band) in layout.offer_rows.iter().enumerate() {
            if index < view.page.offer_tasks.len() {
                hits.push(Spot {
                    hit: Hit::FilesOfferRow(index),
                    band: *band,
                });
            }
        }
        for (index, key) in FILES_QUEUE_BUTTONS.iter().enumerate() {
            if let Some(band) = layout.queue_buttons.get(index).filter(|b| b.w > 0.0) {
                // A disabled button is still a **target** (it carries the
                // tooltip that says why), and its click does nothing: the
                // action itself refuses (`files_button`).
                hits.push(Spot {
                    hit: Hit::FilesQueueButton(key),
                    band: *band,
                });
            }
        }
        for (id, action, band) in &layout.row_actions {
            hits.push(Spot {
                hit: Hit::FilesRowAction(*id, *action),
                band: *band,
            });
        }
        // The **answers** of the questions, in the rows that ask.
        for question in &layout.answers {
            hits.push(Spot {
                hit: Hit::FilesQueueApplyToAll(question.id),
                band: question.apply_all,
            });
            for (answer, band) in &question.buttons {
                hits.push(Spot {
                    hit: Hit::FilesQueueAnswer(question.id, *answer),
                    band: *band,
                });
            }
        }
    }
    hits
}

/// `text` cut from the **left** to fit `max`: `…/var/log/nginx`. The end of a
/// path is the part that says where you are.
pub fn ellipsize_start(m: &Measurer, text: &str, max: f32) -> String {
    if m.width(text) <= max {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    for start in 1..=chars.len() {
        let tail: String = std::iter::once('…')
            .chain(chars[start..].iter().copied())
            .collect();
        if m.width(&tail) <= max {
            return tail;
        }
    }
    String::new()
}

/// A **path** cut to fit `max` with its **last part whole**:
/// `/srv/rel…/app-1.4.2.tar.gz`. The folder is what gives way; the name is
/// the fact the person reads. A name that alone does not fit is cut in the
/// middle with its extension kept.
pub fn ellipsize_path_keep_name(m: &Measurer, path: &str, max: f32) -> String {
    if m.width(path) <= max {
        return path.to_string();
    }
    let Some(slash) = path.rfind('/').or_else(|| path.rfind('\\')) else {
        return ellipsize_name(m, path, max);
    };
    let (head, tail) = path.split_at(slash);
    let name_part = format!("…{tail}");
    if m.width(&name_part) > max {
        return ellipsize_name(m, &path[slash + 1..], max);
    }
    let chars: Vec<char> = head.chars().collect();
    for keep in (0..chars.len()).rev() {
        let candidate: String = chars[..keep].iter().collect::<String>() + &name_part;
        if m.width(&candidate) <= max {
            return candidate;
        }
    }
    name_part
}

/// A **file name** cut in the **middle** to fit `max`, with the extension
/// still visible: `very_long_…_2026.json`.
///
/// The right-hand cut (`Measurer::ellipsize`) makes `settings…` and
/// `window…` out of two different files — the part that tells them apart is
/// the part it eats. The middle cut keeps both ends of the name, and the
/// **extension** above all: it is what says what the file is. A name with
/// no extension (a folder, most often) is cut in the middle all the same.
///
/// When not even `…` fits, the answer is the **empty string**, the same
/// honesty [`Measurer::ellipsize`] keeps.
pub fn ellipsize_name(m: &Measurer, name: &str, max: f32) -> String {
    if m.width(name) <= max {
        return name.to_string();
    }
    if m.width("…") > max {
        return String::new();
    }
    let chars: Vec<char> = name.chars().collect();
    // The **extension**: what the last dot leaves, when there is a stem
    // before it and something after it. A leading dot is a hidden file's
    // mark, not an extension.
    let dot = chars
        .iter()
        .rposition(|c| *c == '.')
        .filter(|i| *i > 0 && *i + 1 < chars.len());
    let (stem, extension): (&[char], String) = match dot {
        Some(i) => (&chars[..i], chars[i..].iter().collect()),
        None => (&chars[..], String::new()),
    };
    // The extension is kept when it fits beside the ellipsis; a name whose
    // extension alone fills the room is cut in the middle like any other.
    let (base, suffix): (&[char], String) =
        if !extension.is_empty() && m.width(&extension) + m.width("…") <= max {
            (stem, extension)
        } else {
            (&chars[..], String::new())
        };
    // The most characters of `base` that fit around the ellipsis, the head
    // taking the odd one: `head + '…' + tail + suffix`. The width is the
    // assembled string's own, so the kerning into the ellipsis is counted.
    let assemble = |kept: usize| -> String {
        let head = kept.div_ceil(2);
        let tail = kept / 2;
        let mut out: String = base[..head].iter().collect();
        out.push('…');
        out.extend(base[base.len() - tail..].iter());
        out.push_str(&suffix);
        out
    };
    let mut lo = 0usize;
    let mut hi = base.len();
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if m.width(&assemble(mid)) <= max {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    assemble(lo)
}

/// The icon of a file-list row: folder, file or link, in the selected row's own
/// role when the row is selected (the amber folder and the grey file were
/// barely visible on the selection plate).
///
/// **One** function for the sidebar's rows and the Files page's rows, so the
/// two browsers draw the same entry with the same picture.
pub(crate) fn entry_icon_id(
    kind: crate::file_pane::EntryKind,
    selected: bool,
) -> crate::icons::IconId {
    use crate::file_pane::EntryKind;
    match (kind, selected) {
        (EntryKind::Directory, true) => crate::icons::IconId("folder_selected"),
        (EntryKind::Symlink, true) => crate::icons::IconId("entry_symlink_selected"),
        (_, true) => crate::icons::IconId("entry_file_selected"),
        (EntryKind::Symlink, false) => crate::icons::icon_for_key("entry.symlink")
            .expect("the symlink rows have icons in the command table"),
        (EntryKind::Directory, false) => crate::icons::icon_for_key("row.folder")
            .expect("the folder rows have icons in the command table"),
        (_, false) => crate::icons::icon_for_key("entry.file")
            .expect("the file rows have icons in the command table"),
    }
}

/// The plate of a file-list row: the selected row is the `btn2` fill with a
/// three pixel accent bar on its left edge. A pane that does **not** have the
/// keyboard (`active` false) **dims** its selection — a half-strength fill
/// and no accent bar — so the person can tell which pane the keys will act
/// on.
///
/// Shared by the sidebar's rows and the Files page's rows.
pub(crate) fn paint_file_selection(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    band: &Band,
    selected: bool,
    hovered: bool,
    active: bool,
) {
    let tokens = crate::look::FormTokens::from(cfg);
    let look = crate::look::selected_row_look(selected, hovered, &tokens);
    if let Some(mut plate_fill) = look.fill {
        if selected && !active {
            plate_fill = crate::look::mix(cfg.surface_1, plate_fill, 0.5);
        }
        c.rects.push(
            Rect::solid(band.x, band.y, band.w, band.h, plate_fill).rounded(cfg.corner_radius),
        );
    }
    if selected && active {
        let inset = (2.0 * cfg.scale).round();
        fill(
            c,
            &Band::at(
                band.x,
                band.y + inset,
                (3.0 * cfg.scale).round().max(1.0),
                (band.h - 2.0 * inset).max(0.0),
            ),
            cfg.accent,
        );
    }
}

/// The text of one row of the **SFTP pane** — the name, and for a **link**
/// the arrow and its target.
///
/// ## Why it is a function and not a line in the painter
///
/// Because the painter draws it and a test reads it, and two spellings of the
/// same row are two answers to "what does the pane say about this link".
pub fn sftp_row_text(row: &crate::sftp_pane::PaneRow) -> String {
    match &row.target {
        Some(target) => format!("{} -> {target}", row.name),
        None => row.name.clone(),
    }
}

/// One pane's **path field**: the sunken well the window's other inputs use,
/// with the folder in it — and, while it has the keyboard, the caret, the
/// selection and the accent border.
pub(super) fn paint_path_field(
    c: &mut Chrome,
    m: &Measurer,
    cfg: &ChromeConfig,
    field: Band,
    shown: (&str, Option<&str>),
    edit: Option<&crate::transfer_queue::PathEdit>,
    art: (crate::icons::IconResolver<'_>, [f32; 4]),
) {
    let (path, alias) = shown;
    let (icons, arrow_colour) = art;
    if field.is_empty() {
        return;
    }
    let px = m.px;
    // The well is **inset** from the header row's top and bottom edge: the
    // row is flush against the tab strip and wears the focused pane's 2 px
    // accent bar, and a well as tall as the row put the breadcrumb's text
    // against both. The text band and the click target stay the whole
    // field.
    let inset = (3.0 * cfg.scale).round().min(field.h * 0.25);
    let mut well = Rect::solid(
        field.x,
        field.y + inset,
        field.w,
        (field.h - 2.0 * inset).max(0.0),
        cfg.sunken,
    )
    .rounded(cfg.corner_radius);
    if edit.is_some() {
        well = well.bordered(QUICK_FIELD_BORDER_PX, cfg.accent);
    }
    c.rects.push(well);
    // The folder icon at the left and the drop-down arrow at the right, as in
    // the sidebar's path box: the text lives between them.
    let folder = path_box_icon(field, cfg);
    if !icon_quad(
        c,
        icons,
        entry_icon_id(crate::file_pane::EntryKind::Directory, false),
        folder.x,
        folder.y,
        folder.w,
    ) {
        fallback_initial(c, cfg, m, folder.x, folder.y, folder.w, "/");
    }
    let arrow = path_box_arrow(field, cfg);
    paint_chevron(
        c,
        cfg,
        arrow.x + arrow.w * 0.5,
        arrow.y + arrow.h * 0.5,
        arrow_colour,
    );
    let inner = crate::path_field::files_text_band(field, cfg);
    // The **alias** in front of the folder — the host the folder is on.
    //
    // It is **decoration**: the field's own value is the folder, and the
    // alias stands in front of it like a label. A narrow field therefore
    // keeps the alias and cuts the folder, and the person always reads
    // **which host** the folder is on.
    let alias_text = alias
        .map(str::trim)
        .filter(|alias| !alias.is_empty())
        .map(|alias| format!("{alias}:"))
        .unwrap_or_default();
    let alias_w = m.width(&alias_text);
    let text_band = Band::at(
        inner.x + alias_w,
        inner.y,
        (inner.w - alias_w).max(0.0),
        inner.h,
    );
    if !alias_text.is_empty() {
        c.labels.push(Label {
            x: inner.x,
            y: text_y(&inner, m),
            text: alias_text,
            color: cfg.text_muted,
            face: FaceId::UI,
            px,
        });
    }
    // The **window**: the one answer to "where is the text".
    //
    // The painter and the click handler read the same window, so the caret
    // cannot be drawn at one place and edited at another. A field that is not
    // being edited shows the folder with its **middle** elided — the head and
    // the tail of a path say where it is, and the cut is in the middle.
    let (value, caret) = match edit {
        Some((text, caret, _)) => (text.as_str(), *caret),
        None => (path, path.chars().count()),
    };
    let window = crate::path_field::Window::of(value, caret, text_band.w, cfg.units(1.0), m);
    let Some((_, _, selection)) = edit else {
        // Not focused: the folder, cut at its **start** so its end stays
        // readable (the window of a caret at the end).
        c.labels.push(Label {
            x: text_band.x,
            y: text_y(&text_band, m),
            text: window.drawn,
            color: cfg.text_primary,
            face: FaceId::UI,
            px,
        });
        return;
    };
    let chars: Vec<char> = value.chars().collect();
    let width_of = |from: usize, to: usize| -> f32 {
        let part: String = chars[from.min(chars.len())..to.min(chars.len())]
            .iter()
            .collect();
        m.width(&part)
    };
    // The value's own characters start after the ellipsis, when the window is
    // cut at its front.
    let origin = window.text_x(text_band.x, &|text| m.width(text));
    if let Some((a, b)) = *selection {
        let x0 = origin + width_of(window.start, a.max(window.start));
        let x1 = origin + width_of(window.start, b.max(window.start));
        let mut colour = cfg.accent_muted;
        colour[3] = 0.45;
        fill(
            c,
            &Band::at(x0, inner.y, (x1 - x0).max(0.0), inner.h),
            colour,
        );
    }
    c.labels.push(Label {
        x: text_band.x,
        y: text_y(&text_band, m),
        text: window.drawn,
        color: cfg.text_primary,
        face: FaceId::UI,
        px,
    });
    let caret_x = origin + width_of(window.start, caret.max(window.start));
    if caret_x < inner.x + inner.w {
        fill(c, &field_caret_band(inner, caret_x, m), cfg.text_primary);
    }
}

/// Draws the **Files page**.
///
/// ## The page is drawn **in the band**
///
/// Over the terminal, which **keeps running** behind it — the page is not a
/// floating sheet. The terminal behind the page is the
/// session's own, and the page's own surface is drawn over the band's
/// background.
///
/// ## The rows come from the **map**
///
/// For the reason the tree's rows and the SFTP pane's rows come from it: the
/// row that is drawn and the row that is clicked have to be the same row.
pub(super) fn paint_files_page(
    m: &Measurer,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    view: &FilesPageView<'_>,
    state: &ChromeState<'_>,
    map: &HitMap,
    icons: crate::icons::IconResolver<'_>,
) {
    let layout = view.layout;
    if layout.page.is_empty() {
        return;
    }

    paint_files_surfaces(c, cfg, layout);
    paint_files_path_bars(m, c, cfg, view, state, icons);
    // The page's **close control** — the `✕` at the path line's right end.
    paint_page_close(c, cfg, &layout.close, icons, state);

    paint_files_panes(m, c, cfg, view, state, map, icons);
    paint_files_toolbars(c, cfg, view, state, icons);
    if layout.transfers.h > 0.0 {
        paint_files_transfers(m, c, cfg, view, state, map, icons);
    }
    paint_files_command_bar(m, c, cfg, view, state);
    // The open drop-down or column menu, on a layer of its own over the page.
    if let Some(float) = view.float {
        let laid = files_float_layout(cfg, m, layout, float);
        paint_float(c, cfg, m, &laid, float.list.selected, float.list.hover);
    }
}

/// One part of the **Files page**, drawn on its own.
///
/// The page is drawn in parts — the surfaces, the two path bars, the
/// two panes, the panes' toolbars and the Transfers area — and each
/// part is a function of its own, so that a change to one of them
/// is a change to a function and not to the page's only painter.
fn paint_files_surfaces(c: &mut Chrome, cfg: &ChromeConfig, layout: &FilesPageLayout) {
    // The page's own surface, over the terminal band's background.
    fill(c, &layout.page, cfg.surface_1);
    // Each list is a contained pane, with a quiet frame.
    for pane in [&layout.local_panel, &layout.remote_panel] {
        fill(c, pane, cfg.surface_1);
        outline_hairline(c, pane, cfg);
    }
    // The splitter: a quiet bar between the panes.
    fill(c, &layout.splitter, cfg.surface_2);
    // The **Transfers** area's own surface: the foot is an area, and not the
    // last row of the panes above it.
    fill(c, &layout.transfers, cfg.surface_2);
    outline_hairline(c, &layout.transfers, cfg);
}

/// One part of the **Files page**, drawn on its own.
///
/// The page is drawn in parts — the surfaces, the two path bars, the
/// two panes, the panes' toolbars and the Transfers area — and each
/// part is a function of its own, so that a change to one of them
/// is a change to a function and not to the page's only painter.
fn paint_files_path_bars(
    m: &Measurer,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    view: &FilesPageView<'_>,
    state: &ChromeState<'_>,
    icons: crate::icons::IconResolver<'_>,
) {
    use crate::transfer_queue::PaneSide;
    let layout = view.layout;
    let page = view.page;
    let px = m.px;
    // --- the toolbar's strip and the two path bars --------------------------
    let no_path = Default::default();
    fill(c, &layout.local_path, cfg.surface_2);
    fill(c, &layout.remote_path, cfg.surface_2);
    for (bar, label_band, field, word_key, side, edit) in [
        (
            layout.local_path,
            layout.local_label,
            layout.local_field,
            "transfer-queue.local-label",
            PaneSide::Local,
            page.local_path_edit.as_ref(),
        ),
        (
            layout.remote_path,
            layout.remote_label,
            layout.remote_field,
            "transfer-queue.remote-label",
            PaneSide::Remote,
            page.remote_path_edit.as_ref(),
        ),
    ] {
        let focused = page.focus == PaneSide::Local && side == PaneSide::Local
            || page.focus == PaneSide::Remote && side == PaneSide::Remote;
        // The pane that has the keyboard wears a 2 px accent bar on its top
        // edge (Files redesign, part 3).
        if focused {
            fill(
                c,
                &Band::at(bar.x, bar.y, bar.w, (2.0 * cfg.scale).round().max(1.0)),
                cfg.accent,
            );
        }
        // The small label: *Local* / *Remote*; the live pane's is the accent.
        c.labels.push(Label {
            x: label_band.x,
            y: text_y(&label_band, m),
            text: m.ellipsize(&emuterra_session::tr!(word_key), label_band.w),
            color: if focused { cfg.accent } else { cfg.text_muted },
            face: FaceId::UI,
            px,
        });
        let disabled = side == PaneSide::Remote && !page.remote_available;
        let (path, alias) = match side {
            _ if disabled => (&no_path, None),
            PaneSide::Local => (&page.local_path, None),
            // The **alias** in front of the remote folder: the page says
            // which host the folder is on.
            PaneSide::Remote => (&page.remote_path, page.remote_alias.as_deref()),
        };
        let side_open = page.path_menu == Some(side);
        let hot = state.hovered.as_ref() == Some(&Hit::FilesPathArrow(side));
        let arrow_colour = if disabled {
            crate::look::surface_for(crate::look::Interaction::Disabled, cfg).text
        } else if side_open {
            cfg.accent
        } else if hot {
            cfg.text_primary
        } else {
            cfg.text_muted
        };
        paint_path_field(c, m, cfg, field, (path, alias), edit, (icons, arrow_colour));
    }
}

/// One part of the **Files page**, drawn on its own.
///
/// The page is drawn in parts — the surfaces, the two path bars, the
/// two panes, the panes' toolbars and the Transfers area — and each
/// part is a function of its own, so that a change to one of them
/// is a change to a function and not to the page's only painter.
fn paint_files_panes(
    m: &Measurer,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    view: &FilesPageView<'_>,
    state: &ChromeState<'_>,
    map: &HitMap,
    icons: crate::icons::IconResolver<'_>,
) {
    use crate::transfer_queue::PaneSide;
    let layout = view.layout;
    let page = view.page;
    let px = m.px;
    let tokens = crate::look::FormTokens::from(cfg);
    // --- the two panes -----------------------------------------------------
    for (side, area, columns, headers, rows, cursor, sort, cols) in [
        (
            PaneSide::Local,
            layout.local,
            &layout.local_columns,
            &layout.local_headers,
            &page.local,
            page.local_cursor,
            page.local_sort,
            &page.local_cols,
        ),
        (
            PaneSide::Remote,
            layout.remote,
            &layout.remote_columns,
            &layout.remote_headers,
            &page.remote,
            page.remote_cursor,
            page.remote_sort,
            &page.remote_cols,
        ),
    ] {
        // The pane the **keyboard** is in: the region that is a pane, and
        // that pane.
        let focused = matches!(
            (page.region, side),
            (crate::transfer_queue::FilesRegion::Local, PaneSide::Local)
                | (crate::transfer_queue::FilesRegion::Remote, PaneSide::Remote)
        );
        // The **header row**: the columns' own headings, on the pane's raised
        // header surface, as a table header.
        let header = Band::at(area.x, area.y, area.w, columns.header.h);
        fill(c, &header, cfg.surface_2);
        for (index, column) in columns.columns.iter().enumerate() {
            let Some(word) = headers.get(index) else {
                continue;
            };
            let band = Band::at(area.x + column.x, header.y, column.w, header.h);
            // The **sort arrow**: the column the listing is sorted by wears
            // it, and the arrow says in which direction — a header that says
            // *which* column and not *which way* leaves the person to guess
            // the order they are looking at.
            let arrow = sort
                .filter(|(column, _)| cols.get(index).and_then(|c| c.sort()) == Some(*column))
                .map(|(_, descending)| if descending { SORT_DOWN } else { SORT_UP });
            // The arrow stands right after the word, so that it cannot be
            // read as the next column's.
            let arrow_gap = arrow.map_or(0.0, |_| cfg.units(0.5));
            let arrow_w = arrow.map_or(0.0, |mark| m.width(mark));
            let shown = m.ellipsize(word, (band.w - arrow_w - arrow_gap).max(0.0));
            let arrow_x = band.x + m.width(&shown) + arrow_gap;
            c.labels.push(Label {
                x: band.x,
                y: text_y(&band, m),
                text: shown,
                // The sorted column's own heading is **not** muted: it is the
                // column the person chose, and it should say so.
                color: if arrow.is_some() {
                    cfg.text_primary
                } else {
                    cfg.text_muted
                },
                face: FaceId::UI,
                px,
            });
            if let Some(mark) = arrow {
                c.labels.push(Label {
                    x: arrow_x,
                    y: text_y(&band, m),
                    text: mark.to_string(),
                    color: cfg.text_muted,
                    face: FaceId::UI,
                    px,
                });
            }
        }
        // The 2 px **load bar**, on the lower edge of the pane's own header:
        // that band is there whether or not a listing runs, so the bar's start
        // moves nothing. The local pane reads the same state the remote pane
        // does (CODE-A-9).
        let load = match side {
            PaneSide::Local => page.local_load,
            PaneSide::Remote => page.remote_load,
        };
        let bar_h = (2.0 * cfg.scale).round().max(1.0).min(header.h);
        paint_load_bar(
            c,
            cfg,
            Band::at(header.x, header.y + header.h - bar_h, header.w, bar_h),
            load,
            crate::file_state::animation_ms(),
        );
        // The rows: the name, the size and the date, in the columns' own
        // places. The **selected** row is drawn as selected and the **cursor**
        // row wears the accent — the two marks are different facts, and a
        // person has to be able to tell them apart.
        let offset = match side {
            PaneSide::Local => page.local_offset,
            PaneSide::Remote => page.remote_offset,
        };
        for (index, row) in (offset..).zip(rows.iter()) {
            let Some(spot) = map
                .files_hits
                .iter()
                .find(|s| matches!(s.hit, Hit::FilesRow(whose, i) if whose == side && i == index))
            else {
                continue;
            };
            // The **selection** has its own look: a `surface_3` plate with a
            // **three pixel** `accent` bar on the row's left edge — and the
            // **keyboard** is a **ring**. They are two different facts, and
            // a page that drew both as an accent border would not be able to
            // say which is which.
            let hovered = state.hovered.as_ref() == Some(&spot.hit);
            let look = crate::look::selected_row_look(row.selected, hovered, &tokens);
            // *Compare*'s mark: a muted tint of a theme colour under the row
            // (the selection, drawn after it, stays readable on top).
            if let Some(mark) = row.mark {
                let base = match mark {
                    crate::transfer_queue::CompareMark::Only => cfg.success,
                    crate::transfer_queue::CompareMark::Newer => cfg.accent,
                    crate::transfer_queue::CompareMark::Different => cfg.warning,
                };
                c.rects.push(
                    Rect::solid(
                        spot.band.x,
                        spot.band.y,
                        spot.band.w,
                        spot.band.h,
                        crate::look::mix(cfg.surface_1, base, 0.24),
                    )
                    .rounded(cfg.corner_radius),
                );
            }
            // Selection is a flat row fill. Keep keyboard
            // focus as its separate ring so the two states remain distinct.
            paint_file_selection(c, cfg, &spot.band, row.selected, hovered, focused);
            // The **ring** is the keyboard's mark, and it is on the cursor of
            // the pane that **has** the keyboard: two rings would say two
            // panes have it, and none would say which.
            if cursor == Some(index) && focused {
                focus_ring(c, &spot.band, cfg);
            }
            let type_label = file_kind_label(row.kind);
            for (column_index, cell) in cols
                .iter()
                .map(|column| match column {
                    crate::sidebar_columns::Column::Name => &row.name,
                    crate::sidebar_columns::Column::Size => &row.size,
                    crate::sidebar_columns::Column::Modified => &row.modified,
                    crate::sidebar_columns::Column::Type => &type_label,
                    crate::sidebar_columns::Column::Permissions
                    | crate::sidebar_columns::Column::Owner => &row.name,
                })
                .enumerate()
            {
                let Some(column) = columns.columns.get(column_index) else {
                    continue;
                };
                let band = Band::at(area.x + column.x, spot.band.y, column.w, spot.band.h);
                // The **Name** cell starts with the entry's icon: folder,
                // file or symlink, at the sidebar's own small size.
                let mut text_x0 = band.x + cfg.units(0.5);
                if column_index == 0 {
                    let edge = cfg.small_icon_px.min(band.h);
                    // The **selected** row's icon is drawn in the selected
                    // label's own role (`text_on_accent`): the amber folder and
                    // the grey file were barely visible on the accent fill.
                    let id = entry_icon_id(row.kind, row.selected);
                    icon_quad(c, icons, id, text_x0, band.y + (band.h - edge) * 0.5, edge);
                    text_x0 += edge + cfg.units(0.5);
                }
                let room = (band.x + band.w - text_x0).max(0.0);
                // The **Name** cell is cut in the middle with its extension
                // kept; the metadata cells are short
                // and keep the window's ordinary right-hand cut.
                let text = if column_index == 0 {
                    ellipsize_name(m, cell, room)
                } else {
                    m.ellipsize(cell, room)
                };
                c.labels.push(Label {
                    x: text_x0,
                    y: text_y(&band, m),
                    text,
                    // A **selected** row's words are the selected row's words:
                    // the `label` colour of the selected look, as the tree's own
                    // selected row draws them. While the remote listing is
                    // being waited for the rows are the old ones and fade.
                    color: dimmed(look.text, load, cfg),
                    face: FaceId::UI,
                    px,
                });
            }
        }
        // *Compare*'s summary in the pane's status line. The remote pane's own
        // messages (a refused path, a slow listing) take the line first.
        let compare_line = match side {
            PaneSide::Local => &page.local_compare,
            PaneSide::Remote => &page.remote_compare,
        };
        let status_band = match side {
            PaneSide::Local => layout.local_status,
            PaneSide::Remote => layout.remote_status,
        };
        let status_taken = side == PaneSide::Remote
            && (page.path_error.is_some() || !page.remote_status.is_empty());
        if !compare_line.is_empty() && !status_taken && !status_band.is_empty() {
            fill(c, &status_band, cfg.surface_2);
            c.labels.push(Label {
                x: status_band.x + cfg.units(1.0),
                y: text_y(&status_band, m),
                text: m.ellipsize(compare_line, (status_band.w - cfg.units(2.0)).max(0.0)),
                color: cfg.text_muted,
                face: FaceId::UI,
                px,
            });
        }
        // The remote pane's **status line** (always reserved) and its failed
        // listing's **block**, which takes the rows' place.
        if side == PaneSide::Remote {
            let status = layout.remote_status;
            // The reason a typed path was refused takes the status line while
            // it stands: the row is always there, so nothing moves.
            if let Some(reason) = page.path_error.as_deref() {
                fill(c, &status, cfg.surface_2);
                c.labels.push(Label {
                    x: status.x + cfg.units(1.0),
                    y: text_y(&status, m),
                    text: m.ellipsize(reason, (status.w - cfg.units(2.0)).max(0.0)),
                    color: cfg.danger,
                    face: FaceId::UI,
                    px,
                });
            } else if let (false, Some(cancel)) =
                (page.remote_status.is_empty(), layout.remote_cancel)
            {
                c.labels.push(Label {
                    x: status.x + cfg.units(1.0),
                    y: text_y(&status, m),
                    text: m.ellipsize(
                        &page.remote_status,
                        (status.w - cancel.w - cfg.units(2.0)).max(0.0),
                    ),
                    color: cfg.text_muted,
                    face: FaceId::UI,
                    px,
                });
                paint_state_button(
                    c,
                    m,
                    cfg,
                    state,
                    cancel,
                    Hit::StateButton(
                        crate::file_state::StateSurface::PageRemote,
                        crate::file_state::StateButton::Cancel,
                    ),
                    &emuterra_session::tr!("state-block.cancel"),
                );
            }
            if let Some(laid) = &layout.remote_block {
                paint_state_block(
                    c,
                    m,
                    cfg,
                    laid,
                    crate::file_state::StateSurface::PageRemote,
                    page.remote_details_open,
                    state,
                );
            }
        }
        // **Skeleton rows** where the rows will be: the listing has no old rows
        // to keep and has been waited for more than a second.
        let skeleton = match side {
            PaneSide::Local => page.local_skeleton,
            PaneSide::Remote => page.remote_skeleton,
        };
        if skeleton && rows.is_empty() {
            let top = area.y + header.h;
            let bottom = if side == PaneSide::Remote && !layout.remote_status.is_empty() {
                layout.remote_status.y.min(area.y + area.h)
            } else {
                area.y + area.h
            };
            paint_skeleton_rows(
                c,
                cfg,
                Band::at(area.x, top, area.w, (bottom - top).max(0.0)),
                cfg.tree_row_pitch,
                cfg.tree_row_height,
            );
        }
        // The **empty state**: the sentence, and the action under it, where
        // the rows would be. A pane with no rows and no sentence is a blank
        // rectangle, and a blank rectangle says nothing about what the pane
        // is for or what fills it.
        if rows.is_empty() {
            let empty = match side {
                PaneSide::Local => page.local_empty.as_ref(),
                PaneSide::Remote => page.remote_empty.as_ref(),
            };
            if let Some(empty) = empty {
                let rows_area = Band::at(
                    area.x,
                    area.y + header.h,
                    area.w,
                    (area.h - header.h).max(0.0),
                );
                draw_empty_state(c, m, cfg, rows_area, empty, px, icons, false);
                // The **action** is a button, and the pane's own band is where
                // it stands.
                let band = match side {
                    PaneSide::Local => layout.local_empty_action,
                    PaneSide::Remote => layout.remote_empty_action,
                };
                if let (Some(band), Some(action)) = (band, empty.action.as_ref()) {
                    let hit = Hit::FilesEmptyAction(side);
                    let look = crate::look::button_look(
                        crate::modal::ButtonRole::Secondary,
                        crate::look::interaction_of(&hit, state, true),
                        &tokens,
                    );
                    plate(c, &band, &look, cfg);
                    push_button_label(
                        c,
                        m,
                        &Band::at(
                            band.x + tokens.button_pad,
                            band.y,
                            (band.w - 2.0 * tokens.button_pad).max(0.0),
                            band.h,
                        ),
                        action,
                        look.text,
                        FaceId::UI,
                    );
                }
            }
        }
        // The pane's **own scrollbar**, in its own band above the Transfers
        // area: a thumb only when there are more rows than fit.
        let (bar, first, shown) = match side {
            PaneSide::Local => (layout.local_bar, layout.local_first, layout.local_shown),
            PaneSide::Remote => (layout.remote_bar, layout.remote_first, layout.remote_shown),
        };
        paint_list_thumb(c, cfg, bar, rows.len(), shown, first);
    }
}

/// One part of the **Files page**, drawn on its own.
///
/// The page is drawn in parts — the surfaces, the two path bars, the
/// two panes, the panes' toolbars and the Transfers area — and each
/// part is a function of its own, so that a change to one of them
/// is a change to a function and not to the page's only painter.
fn paint_files_toolbars(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    view: &FilesPageView<'_>,
    state: &ChromeState<'_>,
    icons: crate::icons::IconResolver<'_>,
) {
    use crate::transfer_queue::PaneSide;
    let layout = view.layout;
    let page = view.page;
    // --- the pane's **icon toolbar**, in the pane it acts on -----------------
    //
    // The unified design system: the pane's row is a row of **ghost icon
    // buttons** — no plate at rest, a plate under the pointer — and the words
    // live in the **tooltips** and in the *More* menu.
    for (side, buttons) in [
        (PaneSide::Local, &layout.local_tool_buttons),
        (PaneSide::Remote, &layout.remote_tool_buttons),
    ] {
        // The **remote** pane's toolbar is **disabled** when the session has no
        // remote side: the buttons are drawn in the disabled look and they are
        // not targets.
        let disabled = side == PaneSide::Remote && !page.remote_available;
        for (index, tool) in files_pane_toolbar(side).iter().enumerate() {
            let Some(band) = buttons.get(index) else {
                continue;
            };
            let hit = Hit::FilesTool(side, *tool);
            let focused = !disabled
                && page.focus == side
                && page.region == crate::transfer_queue::FilesRegion::Toolbar
                && page.button == index;
            // The **ghost** look: no fill and no border at rest, a plate under
            // the pointer.
            let interaction = if disabled {
                crate::look::Interaction::Disabled
            } else {
                crate::look::interaction_of(&hit, state, true)
            };
            if focused || interaction == crate::look::Interaction::Hover {
                let look = crate::look::surface_for(
                    if focused {
                        crate::look::Interaction::Focused
                    } else {
                        crate::look::Interaction::Hover
                    },
                    cfg,
                );
                plate(c, band, &look, cfg);
            }
            // The **icon**: 16 px, the system's own size for an inline icon,
            // centred in the button's own square.
            //
            // And the **destructive** one wears the danger colour **only**
            // under the pointer or with the keyboard: the icons are monochrome
            // at rest, and a red plate at rest is a warning nobody asked for.
            let edge = (band.h * 0.57).min(cfg.small_icon_px.max(16.0));
            let use_name = if *tool == FilesPageTool::Delete
                && (focused || interaction == crate::look::Interaction::Hover)
            {
                "files_delete_danger"
            } else {
                tool.icon().0
            };
            // The **disabled** button's icon is drawn in the disabled colour
            // (the theme's own), and the enabled one in the icon's own tint.
            let quad_x = band.x + (band.w - edge) * 0.5;
            let quad_y = band.y + (band.h - edge) * 0.5;
            let px = edge.round().max(1.0) as u32;
            if let Some(image) = icons(crate::icons::IconId(use_name), px) {
                let mut quad =
                    emuterra_termgpu::pipeline::IconQuad::new(quad_x, quad_y, edge, edge, image);
                if disabled {
                    // The icon's bytes carry the theme's own tint, so a colour
                    // multiply cannot grey a dark (light-theme) icon: fade it
                    // instead.
                    quad.color = faded(quad.color, 0.4);
                }
                c.icons.push(quad);
            }
        }
    }
}

/// One part of the **Files page**, drawn on its own.
///
/// The page is drawn in parts — the surfaces, the two path bars, the
/// two panes, the panes' toolbars and the Transfers area — and each
/// part is a function of its own, so that a change to one of them
/// is a change to a function and not to the page's only painter.
fn paint_files_transfers(
    m: &Measurer,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    view: &FilesPageView<'_>,
    state: &ChromeState<'_>,
    map: &HitMap,
    icons: crate::icons::IconResolver<'_>,
) {
    let layout = view.layout;
    let page = view.page;
    let px = m.px;
    // --- the Transfers area ------------------------------------------------
    // The heading, and the queue's own buttons at its right.
    let heading = emuterra_session::tr!("transfer-queue.transfers");
    c.labels.push(Label {
        x: layout.transfers_heading.x,
        y: text_y(&layout.transfers_heading, m),
        text: m.ellipsize(&heading, layout.transfers_heading.w),
        color: cfg.text_primary,
        face: FaceId::UI,
        px,
    });
    for (index, key) in FILES_QUEUE_BUTTONS.iter().enumerate() {
        let Some(band) = layout.queue_buttons.get(index).filter(|b| b.w > 0.0) else {
            continue;
        };
        let hit = Hit::FilesQueueButton(key);
        let enabled = page.queue_button_enabled(key);
        // The keyboard may rest on a disabled button: the ring says where it
        // is, and the dimmed icon says the button would do nothing.
        let focused =
            page.region == crate::transfer_queue::FilesRegion::QueueButtons && page.button == index;
        // The **ghost** look: no plate at rest, a plate under the pointer,
        // and the icon at 16 px.
        let interaction = if enabled {
            crate::look::interaction_of(&hit, state, true)
        } else {
            crate::look::Interaction::Rest
        };
        if focused || interaction == crate::look::Interaction::Hover {
            let look = crate::look::surface_for(
                if focused {
                    crate::look::Interaction::Focused
                } else {
                    crate::look::Interaction::Hover
                },
                cfg,
            );
            plate(c, band, &look, cfg);
        }
        let edge = (band.h * 0.57).min(cfg.small_icon_px.max(16.0));
        if FILES_QUEUE_BUTTON_ICONS
            .get(index)
            .is_some_and(|name| name.is_empty())
        {
            // A button that wears its word: a plate at rest.
            let look = crate::look::surface_for(
                if !enabled {
                    crate::look::Interaction::Disabled
                } else if focused {
                    crate::look::Interaction::Focused
                } else {
                    interaction
                },
                cfg,
            );
            plate(c, band, &look, cfg);
            let label = emuterra_session::tr!(queue_button_key(key));
            c.labels.push(Label {
                x: band.x + (band.w - m.width(&label)) * 0.5,
                y: text_y(band, m),
                text: label,
                color: look.text,
                face: FaceId::UI,
                px,
            });
            if focused {
                focus_ring_outside(c, band, cfg);
            }
            continue;
        }
        if let Some(use_name) = FILES_QUEUE_BUTTON_ICONS.get(index) {
            // The **cancel all** wears the danger colour only under the pointer
            // or with the keyboard.
            let danger = *use_name == "files_delete"
                && (focused || interaction == crate::look::Interaction::Hover);
            icon_quad(
                c,
                icons,
                crate::icons::IconId(if danger {
                    "files_delete_danger"
                } else {
                    use_name
                }),
                band.x + (band.w - edge) * 0.5,
                band.y + (band.h - edge) * 0.5,
                edge,
            );
        }
        if !enabled {
            // A button that would do nothing is dimmed, not hidden: the
            // place of the control stays (no layout shift).
            if let Some(quad) = c.icons.last_mut() {
                quad.color = [0.38; 4];
            }
        }
        if focused {
            // The keyboard's own mark: the focus ring **outside** the
            // plate.
            focus_ring_outside(c, band, cfg);
        }
    }
    // The resume offer has a heading and one stacked row per journal task.
    if !page.offer_tasks.is_empty() {
        let heading = emuterra_session::tr!("files.offer-heading");
        c.labels.push(Label {
            x: layout.offer.x,
            y: text_y(&layout.offer, m),
            text: m.ellipsize(&heading, layout.offer.w),
            color: cfg.accent,
            face: FaceId::UI,
            px,
        });
        for (task, band) in page.offer_tasks.iter().take(4).zip(&layout.offer_rows) {
            if page
                .chosen_offer
                .as_ref()
                .is_some_and(|(id, target)| id == &task.id && target == &task.target)
            {
                fill(c, band, cfg.surface_2);
                focus_ring(c, band, cfg);
            }
            let destination = match task.direction {
                emuterra_transfer::journal::TransferDirection::ToLocal => &task.local,
                emuterra_transfer::journal::TransferDirection::ToServer => &task.remote,
            };
            let name = std::path::Path::new(destination)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let state = match task.state {
                emuterra_transfer::journal::JournalState::Paused => {
                    emuterra_session::tr!("transfer-queue.state.paused")
                }
                emuterra_transfer::journal::JournalState::Running => match task.phase {
                    emuterra_transfer::journal::JournalPhase::Transferring => {
                        emuterra_session::tr!("transfer-queue.state.transferring")
                    }
                    emuterra_transfer::journal::JournalPhase::Verifying => {
                        emuterra_session::tr!("transfer-queue.state.verifying")
                    }
                },
                _ => emuterra_session::tr!("transfer-queue.state.waiting"),
            };
            let progress = format!("{} / {}", task.done_bytes(), task.size);
            let text = format!("{name} · {} · {state} · {progress}", task.alias);
            let inset = cfg.units(1.0);
            c.labels.push(Label {
                x: band.x + inset,
                y: text_y(band, m),
                text: m.ellipsize(&text, (band.w - 2.0 * inset).max(0.0)),
                color: cfg.text_primary,
                face: FaceId::UI,
                px,
            });
        }
        if page.offer_tasks.len() > 4 {
            let text = emuterra_session::tr!(
                "files.offer-more",
                "count" => &(page.offer_tasks.len() - 4).to_string()
            );
            c.labels.push(Label {
                x: layout.offer_more.x,
                y: text_y(&layout.offer_more, m),
                text: m.ellipsize(&text, layout.offer_more.w),
                color: cfg.text_muted,
                face: FaceId::UI,
                px,
            });
        }
    }
    paint_list_thumb(
        c,
        cfg,
        layout.queue_bar,
        page.queue.len(),
        layout.queue_rows.len(),
        layout.queue_first,
    );
    // The table's header row: the seven column titles (numbers right-aligned
    // like their cells) and the separators the person can drag.
    if layout.queue_header.h > 0.0 {
        for (index, key) in QUEUE_COL_TITLES.iter().enumerate() {
            let (x, w) = layout.queue_cols[index];
            let lead = queue_cell_lead(cfg, index);
            let room = (w - lead - cfg.units(1.0)).max(0.0);
            let text = m.ellipsize(&emuterra_session::tr!(key), room);
            let tx = if (3..=5).contains(&index) {
                x + lead + room - m.width(&text)
            } else {
                x + lead
            };
            c.labels.push(Label {
                x: tx,
                y: text_y(&layout.queue_header, m),
                text,
                color: cfg.text_muted,
                face: FaceId::UI,
                px,
            });
            let sep = Band::at(
                x + w - 1.0,
                layout.queue_header.y + layout.queue_header.h * 0.2,
                1.0,
                layout.queue_header.h * 0.6,
            );
            fill(c, &sep, cfg.border);
        }
        let rule = Band::at(
            layout.queue_header.x,
            layout.queue_header.y + layout.queue_header.h - 1.0,
            layout.queue_header.w,
            1.0,
        );
        fill(c, &rule, cfg.border);
    }
    // The queue's rows, and the aggregate line under them.
    for (index, row) in page.queue.iter().enumerate() {
        let Some(spot) = map
            .files_hits
            .iter()
            .find(|s| matches!(s.hit, Hit::FilesQueueRow(i) if i == index))
        else {
            continue;
        };
        // The **question** the row asks, in the row itself: the row's own words, and then what is asked of it.
        let question = page
            .questions
            .iter()
            .filter(|_| {
                !matches!(
                    row.state,
                    crate::transfer_queue::QueueState::Cancelled
                        | crate::transfer_queue::QueueState::Done
                        | crate::transfer_queue::QueueState::Failed
                )
            })
            .find(|question| question.id == row.id);
        // The chosen row wears the selection look: a `surface_3` plate with the
        // three pixel accent bar, and the keyboard's ring on the row's own
        // edge. The text starts **inside** all three (`text_inset`).
        let chosen = page.queue_chosen == Some(row.id);
        if chosen {
            paint_file_selection(c, cfg, &spot.band, true, false, true);
            focus_ring(c, &spot.band, cfg);
        }
        let question_pending = question.is_some();
        // The buttons drawn over the row's right end (answers, Retry...):
        // the table's text stops before them.
        let reserved: f32 = layout
            .answers
            .iter()
            .find(|answers| answers.id == row.id)
            .map(|answers| {
                answers
                    .buttons
                    .iter()
                    .map(|(_, band)| band.w + cfg.units(0.5))
                    .sum::<f32>()
                    + answers.apply_all.w
                    + cfg.units(0.5)
            })
            .unwrap_or(0.0);
        // The words of the seven columns. A batch's row says how many files
        // it holds and adds their bytes up.
        let cells = queue_cells(page, row);
        let (done, total) = (cells.done, cells.total);
        let muted = row.state.is_finished() && row.state != crate::transfer_queue::QueueState::Done;
        let ink = if muted {
            cfg.text_muted
        } else {
            cfg.text_primary
        };
        let reserved_x = spot.band.x + spot.band.w - reserved;
        // `tail`: a path, cut in the middle with its name whole; `right`: a
        // number, set against the cell's right edge.
        let cell = |c: &mut Chrome, index: usize, text: String, tail: bool, right: bool| {
            let (x, w) = layout.queue_cols[index];
            let inner = (w - cfg.units(1.0)).max(0.0);
            let lead = queue_cell_lead(cfg, index);
            let room = (inner - lead).min((reserved_x - x - lead).max(0.0));
            if room <= 0.0 || text.is_empty() {
                return;
            }
            let shown = if tail {
                ellipsize_path_keep_name(m, &text, room)
            } else {
                m.ellipsize(&text, room)
            };
            let tx = if right {
                x + lead + room - m.width(&shown)
            } else {
                x + lead
            };
            c.labels.push(Label {
                x: tx,
                y: text_y(&spot.band, m),
                text: shown,
                color: ink,
                face: FaceId::UI,
                px,
            });
        };
        match cells.disclosure {
            Some(open) => {
                let (x, w) = layout.queue_cols[0];
                let lead = x + queue_cell_lead(cfg, 0);
                let side = queue_chevron_side(cfg);
                let text_x = lead + queue_chevron_room(cfg);
                let room = (x + w - cfg.units(1.0)).min(reserved_x) - text_x;
                if lead + side <= (x + w).min(reserved_x) {
                    super::modal_draw::paint_chevron_strokes(
                        c,
                        lead + side * 0.5,
                        spot.band.y + spot.band.h * 0.5,
                        side,
                        open,
                        ink,
                    );
                }
                if room > 0.0 {
                    c.labels.push(Label {
                        x: text_x,
                        y: text_y(&spot.band, m),
                        text: m.ellipsize(&cells.operation, room),
                        color: ink,
                        face: FaceId::UI,
                        px,
                    });
                }
            }
            None => cell(c, 0, cells.operation.clone(), false, false),
        }
        cell(c, 1, cells.source.clone(), true, false);
        cell(c, 2, cells.destination.clone(), true, false);
        cell(c, 3, cells.transferred.clone(), false, true);
        cell(c, 4, cells.speed.clone(), false, true);
        cell(c, 5, cells.eta.clone(), false, true);
        // The progress column: a bar and its percent while there are bytes to
        // count, the state word beside it (and alone when there is no bar).
        // A question is *Needs an answer*, in the warning colour.
        let (col_x, pw) = layout.queue_cols[6];
        let px0 = col_x + queue_cell_lead(cfg, 6);
        let room = (pw - queue_cell_lead(cfg, 6) - cfg.units(1.0)).min((reserved_x - px0).max(0.0));
        if room > 0.0 {
            if question_pending {
                c.labels.push(Label {
                    x: px0,
                    y: text_y(&spot.band, m),
                    text: m.ellipsize(&emuterra_session::tr!("transfer-queue.needs-answer"), room),
                    color: cfg.warning,
                    face: FaceId::UI,
                    px,
                });
            } else if queue_row_has_bar(row.state, total) {
                let share = (done as f64 / total as f64).clamp(0.0, 1.0) as f32;
                let percent = format!("{} %", (share * 100.0).round() as u32);
                let gap = queue_progress_gap(cfg);
                let percent_w = m.width("100 %");
                // The word's place is reserved for **every** row, so the bars
                // of a moving row and a paused one line up; it is dropped for
                // all rows when the cell is too narrow for it.
                let word_room = gap + queue_state_word_width(m);
                let min_bar = 80.0 * cfg.scale;
                let with_word = room - percent_w - gap - word_room >= min_bar;
                let word = (with_word && queue_row_has_word(row.state)).then(|| row.state.label());
                let word_w = if with_word { word_room } else { 0.0 };
                let bar_w = (room - percent_w - gap - word_w).max(0.0);
                let h = (spot.band.h * 0.3).max(4.0);
                let bar = Band::at(px0, spot.band.y + (spot.band.h - h) / 2.0, bar_w, h);
                fill(c, &bar, cfg.sunken);
                let colour = if row.state == crate::transfer_queue::QueueState::Done {
                    cfg.success
                } else if row.state == crate::transfer_queue::QueueState::Paused {
                    cfg.text_muted
                } else {
                    cfg.accent
                };
                fill(c, &Band::at(bar.x, bar.y, bar.w * share, bar.h), colour);
                c.labels.push(Label {
                    x: px0 + bar_w + gap + percent_w - m.width(&percent),
                    y: text_y(&spot.band, m),
                    text: percent,
                    color: ink,
                    face: FaceId::UI,
                    px,
                });
                if let Some(word) = word {
                    c.labels.push(Label {
                        x: px0 + bar_w + gap + percent_w + gap,
                        y: text_y(&spot.band, m),
                        text: word,
                        color: cfg.text_muted,
                        face: FaceId::UI,
                        px,
                    });
                }
            } else {
                c.labels.push(Label {
                    x: px0,
                    y: text_y(&spot.band, m),
                    text: m.ellipsize(&row.state.label(), room),
                    color: if muted {
                        cfg.text_muted
                    } else {
                        cfg.text_primary
                    },
                    face: FaceId::UI,
                    px,
                });
            }
        }
    }
    // The **queue's** empty state — the sentence and the action, where the
    // rows would be. The area is **always** there, so an
    // empty queue is an area that says what it is for.
    if page.queue.is_empty() {
        if let Some(empty) = page.queue_empty.as_ref() {
            draw_empty_state(c, m, cfg, layout.queue, empty, px, icons, true);
        }
    }
    // The buttons in the rows (ghost icon buttons in the Actions column: a
    // plate under the pointer or when pressed), and the text button *Clear done*.
    for (id, action, band) in &layout.row_actions {
        paint_row_action(m, c, cfg, state, icons, *id, *action, band);
    }
    // The **answers** of the questions, drawn as buttons in the rows that
    // ask.
    for question in &layout.answers {
        let hit = Hit::FilesQueueApplyToAll(question.id);
        let look = crate::look::surface_for(crate::look::interaction_of(&hit, state, true), cfg);
        plate(c, &question.apply_all, &look, cfg);
        c.labels.push(Label {
            x: question.apply_all.x + cfg.units(0.5),
            y: text_y(&question.apply_all, m),
            text: format!(
                "{} {}",
                if question.apply_all_selected {
                    "✓"
                } else {
                    "□"
                },
                emuterra_session::tr!("transfer-queue.apply-all")
            ),
            color: look.text,
            face: FaceId::UI,
            px,
        });
        for (answer, band) in &question.buttons {
            let hit = Hit::FilesQueueAnswer(question.id, *answer);
            let look =
                crate::look::surface_for(crate::look::interaction_of(&hit, state, true), cfg);
            plate(c, band, &look, cfg);
            let label = conflict_answer_label(*answer);
            c.labels.push(Label {
                x: band.x + cfg.units(0.5),
                y: text_y(band, m),
                text: m.ellipsize(&label, (band.w - cfg.units(1.0)).max(0.0)),
                color: look.text,
                face: FaceId::UI,
                px,
            });
        }
    }
    if !page.aggregate.is_empty() {
        c.labels.push(Label {
            x: layout.aggregate.x,
            y: text_y(&layout.aggregate, m),
            text: m.ellipsize(&page.aggregate, layout.aggregate.w),
            color: cfg.text_muted,
            face: FaceId::UI,
            px,
        });
    }
}

/// The command bar: a row of labelled buttons with their keys. An entry that
/// cannot act is drawn disabled, and its reason is the tooltip's.
fn paint_files_command_bar(
    m: &Measurer,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    view: &FilesPageView<'_>,
    state: &ChromeState<'_>,
) {
    let layout = view.layout;
    if layout.command_bar.is_empty() {
        return;
    }
    fill(c, &layout.command_bar, cfg.surface_2);
    let rule = Band::at(
        layout.command_bar.x,
        layout.command_bar.y,
        layout.command_bar.w,
        1.0,
    );
    fill(c, &rule, cfg.border);
    for (index, band) in &layout.command_buttons {
        let entry = &COMMAND_BAR[*index];
        let disabled = command_disabled_reason(entry, view.page.remote_available).is_some();
        let interaction = match (disabled, entry.tool) {
            (true, _) => crate::look::Interaction::Disabled,
            (false, Some(tool)) => {
                crate::look::interaction_of(&Hit::FilesTool(view.page.focus, tool), state, true)
            }
            (false, None) => crate::look::Interaction::Rest,
        };
        let look = crate::look::surface_for(interaction, cfg);
        plate(c, band, &look, cfg);
        let text = if layout.command_keys {
            command_text(entry)
        } else {
            command_word(entry)
        };
        c.labels.push(Label {
            x: band.x + (band.w - m.width(&text)) * 0.5,
            y: text_y(band, m),
            text,
            color: look.text,
            face: FaceId::UI,
            px: m.px,
        });
    }
}

/// One **icon button of a transfer row** (or the text button *Clear done*):
/// a ghost button that wears a plate under the pointer and when pressed.
///
/// One function for the Files queue table and the sidebar's transfer panel, so
/// the two draw the same icons, plates, sizes and danger colour.
#[allow(
    clippy::too_many_arguments,
    reason = "a painter is handed the frame's state explicitly"
)]
pub(crate) fn paint_row_action(
    m: &Measurer,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    state: &ChromeState<'_>,
    icons: crate::icons::IconResolver<'_>,
    id: u64,
    action: crate::chrome::RowAction,
    band: &Band,
) {
    let hit = Hit::FilesRowAction(id, action);
    let interaction = crate::look::interaction_of(&hit, state, true);
    let look = crate::look::surface_for(interaction, cfg);
    let icon = row_action_icon(action);
    if icon.is_empty() {
        plate(c, band, &look, cfg);
        c.labels.push(Label {
            x: band.x + cfg.units(1.0),
            y: text_y(band, m),
            text: m.ellipsize(&action.label(), band.w),
            color: cfg.text_primary,
            face: FaceId::UI,
            px: m.px,
        });
        return;
    }
    // The target is 24 px; the face is drawn a pixel inside it, so the row's
    // focus ring (on the row's own edge) never runs over a face.
    let d = (1.0 * cfg.scale).round().max(1.0);
    let face = Band::at(band.x + d, band.y + d, band.w - 2.0 * d, band.h - 2.0 * d);
    if interaction != crate::look::Interaction::Rest {
        plate(c, &face, &look, cfg);
    }
    let edge = cfg.small_icon_px.max(16.0).min(band.h);
    let danger = matches!(action, crate::chrome::RowAction::Remove)
        && interaction == crate::look::Interaction::Hover;
    icon_quad(
        c,
        icons,
        crate::icons::IconId(if danger { "files_delete_danger" } else { icon }),
        band.x + (band.w - edge) * 0.5,
        band.y + (band.h - edge) * 0.5,
        edge,
    );
}
