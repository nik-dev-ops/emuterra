use super::*;

/// What a click landed on.
///
/// An index into the window's own contents, never a copy of it: `TreeRow(3)`
/// means "the fourth row of `ChromeState::tree`", so a tree that changes between
/// the click and the action cannot send the caller the wrong row.
/// What a button in a transfer row does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowAction {
    /// Stop the transfer and keep its bytes.
    Pause,
    /// Start a paused transfer again.
    Resume,
    /// Stop the transfer for good.
    Cancel,
    /// Queue a failed transfer again.
    Retry,
    /// Show the whole reason of a failed transfer and copy it.
    Details,
    /// Remove the finished rows.
    ClearDone,
    /// Start a cancelled transfer again, from the beginning.
    Restart,
    /// Remove one finished row from the list.
    Remove,
}

impl RowAction {
    /// A stable index, for ids.
    pub fn index(self) -> u64 {
        match self {
            RowAction::Pause => 0,
            RowAction::Resume => 1,
            RowAction::Cancel => 2,
            RowAction::Retry => 3,
            RowAction::Details => 4,
            RowAction::ClearDone => 5,
            RowAction::Restart => 6,
            RowAction::Remove => 7,
        }
    }

    /// The word of the button.
    pub fn label(self) -> String {
        use emuterra_session::tr;
        match self {
            RowAction::Pause => tr!("transfer-queue.pause"),
            RowAction::Resume => tr!("transfer-queue.resume"),
            RowAction::Cancel => tr!("button-cancel"),
            RowAction::Retry => tr!("transfer-queue.retry"),
            RowAction::Details => tr!("transfer-queue.details"),
            RowAction::ClearDone => tr!("transfer-queue.clear-done"),
            RowAction::Restart => tr!("transfer-queue.restart"),
            RowAction::Remove => tr!("transfer-queue.remove"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    /// Empty chrome, or a point between two things.
    Nothing,
    MenuItem(usize),
    /// An index into `TOOLBAR_ITEMS` followed by `TOOLBAR_RIGHT`, which is the
    /// order [`crate::app`] builds `ChromeState::toolbar` in.
    ToolbarButton(usize),
    /// One of the four tabs in the strip at the left edge.
    ///
    /// The **value** and not an index, for the reason `SideTab` exists: the strip's order
    /// is `SIDE_TABS`, so an index would be a second thing that can disagree with it.
    SideTab(SideTab),
    /// An index into `ChromeState::tree`.
    TreeRow(usize),
    /// The **live dot** of the tree row at this index.
    ///
    /// ## A target of its own
    ///
    /// Because the dot is a **control** and not a picture: clicking it jumps to
    /// the session's tab, and clicking the row opens the session. One target
    /// cannot mean two things, and the dot sits **inside** the row's own band,
    /// so the hit map has to be able to tell them apart — the smallest-area
    /// rule does that, because the dot is smaller than the row.
    TreeDot(usize),
    /// The **badge** of the tree row at this index — the row, and the badge's
    /// number in the row.
    ///
    /// ## A target of its own
    ///
    /// Because a badge is a **picture of a fact** and the fact is what the
    /// tooltip says: the badge is the smallest thing in a row, and the
    /// smallest-area rule is what tells it apart from the row it sits in.
    TreeBadge(usize, usize),
    /// A bookmark tag chip in the tree; clicking it filters by that tag.
    TreeTag(usize, usize),
    /// A row of the **Files page**: a row of one of the two panes.
    ///
    /// The **side** and not an index into a list of panes, for the reason
    /// [`Hit::SideTab`] holds its value: the two panes are named things, and
    /// an index would be a second answer to which one a click landed on.
    FilesRow(crate::transfer_queue::PaneSide, usize),
    /// A button in one pane's **Files page** toolbar.
    FilesTool(crate::transfer_queue::PaneSide, FilesPageTool),
    /// The **path field** of one of the Files page's panes: a click gives it
    /// the keyboard, `Enter` navigates.
    FilesPath(crate::transfer_queue::PaneSide),
    /// The drop-down arrow of a pane's path box: opens the parents and the
    /// folders visited before.
    FilesPathArrow(crate::transfer_queue::PaneSide),
    /// A column heading of one pane: a click sorts, a right-click opens the
    /// column menu.
    FilesHeader(crate::transfer_queue::PaneSide, usize),
    /// The separator after a column of one pane's header: dragged to resize.
    FilesColumnEdge(crate::transfer_queue::PaneSide, usize),
    /// The separator after data column `n` of the **queue table's** header:
    /// dragged to resize it, double-clicked to fit it.
    FilesQueueColumnEdge(usize),
    /// A row of the **Files page**'s queue — the transfers the engine holds.
    FilesQueueRow(usize),
    /// The 4 px splitter between the Files page's panes: dragged to resize.
    FilesSplitter,
    /// The top edge of the queue table: dragged to change its height.
    FilesQueueGrip,
    /// The top edge of the sidebar's transfer panel: dragged to resize it.
    SidebarTransfersGrip,
    /// The disclosure triangle of a batch row (the batch's group id).
    FilesQueueDisclosure(u64),
    /// The sidebar's transfer line: opens the Files page at the queue.
    SidebarTransfers,
    /// A command-bar button that cannot act now (its tooltip says why); the
    /// number is its index in `COMMAND_BAR`.
    FilesCommandDisabled(usize),
    /// The **action** of one pane's empty state — the button that fills it.
    FilesEmptyAction(crate::transfer_queue::PaneSide),
    /// A button of a **state block** (a failed listing) or of the slow-listing
    /// row: Retry, Details, Copy details, Cancel.
    StateButton(
        crate::file_state::StateSurface,
        crate::file_state::StateButton,
    ),
    /// A selectable task in the Files page's persisted resume offer.
    FilesOfferRow(usize),
    /// One row of the **Diagnostics page**.
    DiagnosticsRow(usize),
    /// The **Diagnostics page**'s *Open* button.
    DiagnosticsOpen,
    /// The **Diagnostics page**'s *Copy location* button.
    DiagnosticsCopy,
    /// One row of the **Commands page**.
    CommandsRow(usize),
    /// One row of the **Hosts page** — a host of the table.
    HostsRow(usize),
    /// The **Hosts page**'s filter field — the box the person types into.
    HostsFilter,
    /// One **button** of the **Hosts page**'s foot.
    HostsFootButton(usize),
    /// The **Diagnostics door** of the **Hosts page** — the button that opens
    /// the Diagnostics page from the note about the ssh config's problems.
    HostsDiagnostics,
    /// The **empty list's** action on the **Hosts page** — the button that
    /// says how to fill the list.
    HostsEmptyAction,
    /// One row of the **Keybindings page** — an action of the table.
    KeybindingsRow(usize),
    /// The **Keybindings page**'s search field.
    KeybindingsSearch,
    /// One **button** of the **Keybindings page**'s foot.
    KeybindingsFootButton(usize),
    /// The **page's own close control** — the `✕` in the page's header.
    ///
    /// **One** target for **every** page: the pages are a tab in the strip, and
    /// a tab is left with a cross. The target is the same for the five pages
    /// there are today and for the ten the F7b slice migrates, so a control
    /// that is drawn in one place and clicked in another cannot happen.
    PageClose,
    /// One **focusable row** of a **form page**.
    ///
    /// ## Why a target of its own and not the panel's
    ///
    /// Because a **form page** is not a **dialog**: the ten purposes that are
    /// not questions became pages, and a row of a page is a row of the window,
    /// not a row of a dialog floating over it. The sheet's own rows keep
    /// [`Hit::ModalRow`], and the page's rows are named here, so the hit map
    /// never says "a dialog" about a page (a migration is a
    /// change of **container**, never of **behaviour**).
    FormRow(usize),
    /// One **button** of a form page's buttons row.
    FormButton(usize),
    /// The **control** of a form page's `Select` row.
    ///
    /// A click on it opens the **shared list** — the same list every select in
    /// the window opens.
    FormSelect {
        /// The row the control belongs to.
        row: usize,
    },
    /// One **item** of a form page's `List` row.
    FormListItem {
        /// The row the item belongs to.
        row: usize,
        /// The item's own index in the row's list.
        index: usize,
    },
    /// The **thumb** of a form page's **scrollbar**.
    ///
    /// A target of its own, because the thumb is **draggable**: a bar a
    /// person cannot grab is a bar that only the wheel can move, and the wheel
    /// is not the only way a person scrolls.
    FormScrollThumb,
    /// One **notice**, counted from the newest.
    ///
    /// A notice is a **target of its own**: a person clicks it to make it go
    /// away, and a target that cannot be clicked is a thing on the screen
    /// that nobody can get rid of.
    Notice(usize),
    /// The **Help page**'s **search field**.
    HelpSearch,
    /// One row of the **Help page**'s table — the index into the table, and
    /// not into the shown rows.
    HelpRow(usize),
    /// The **Help page**'s **About link**.
    HelpAbout,
    /// One of a **question's answers**, in the row that asks.
    ///
    /// The **row's id** and not an index: the row is the question's own, and
    /// an index would be a second answer to "which row is asking".
    FilesQueueAnswer(u64, crate::transfer_queue::ConflictAnswer),
    /// Toggles applying this conflict answer to the rest of its batch.
    FilesQueueApplyToAll(u64),
    /// One of the **Files page**'s queue buttons.
    ///
    /// The **key** and not an index: the buttons answer by their own key, the
    /// same way the panel's buttons answered, and an index would be a second
    /// answer to which one a click landed on.
    FilesQueueButton(&'static str),
    /// A button **in a queue row** (Files redesign, part 5): the row's id and
    /// what it does. `ClearDone` belongs to the dock's heading and carries `0`.
    FilesRowAction(u64, RowAction),
    /// A row of the **SFTP pane**.
    ///
    /// An index into the pane's **visible rows**, and not into the model's
    /// entries: the pane is a virtualised list, and the row that is drawn and
    /// the row that is clicked have to be the same row.
    SftpRow(usize),
    /// The **path** line of the SFTP pane, which is a field: a click (or
    /// `sftp.path_key`) gives it the keyboard and it is typed into.
    ///
    /// A target of its own rather than [`Hit::SftpEmpty`], because the two do
    /// different things: the path takes the caret, the space around it gives
    /// the pane the keyboard and nothing else.
    SftpPath,
    /// The drop-down arrow at the right end of the path box: it opens the list
    /// of home, `/`, the parents and the last visited folders.
    SftpPathArrow,
    /// The heading of the column at this index: a click sorts by it, a right
    /// click opens the column menu.
    SftpHeader(usize),
    /// The separator after the column at this index: a drag changes its width.
    SftpColumnEdge(usize),
    /// A button of the SFTP pane's **compact toolbar**.
    ///
    /// The value is the button and not an index into [`SFTP_TOOLS`]: the two
    /// would be two answers to "which button is this", and the order is the
    /// table's.
    SftpTool(SftpTool),
    /// One of the Settings page's **foot buttons**.
    ///
    /// The value is the button and not an index into the page's `PAGE_BUTTONS`,
    /// for the reason [`Hit::SftpTool`] carries its value: the buttons are three
    /// named things, and an index would be a second answer to which one a click
    /// landed on. OK · Cancel · Apply are **not** the panel's buttons
    /// ([`Hit::ModalButton`]): one set is the window's, the other is the classic
    /// property sheet's, and one number cannot say which of them was pressed.
    SettingsButton(crate::settings_page::PageButton),
    /// One of the Settings page's **category tabs**: an index into
    /// `sections::SECTIONS`, and not a page's own list.
    ///
    /// The value and not a tab-strip index, for the reason [`Hit::SideTab`] holds
    /// its value: the order is the sections' table's, and an index into the
    /// **drawn** strip would name another category the day the strip scrolled.
    PageCategory(usize),
    /// One of the page's **rows**, by its place in the order the page draws them
    /// (box-major, the schema's order inside a box).
    ///
    /// An index into the **drawn** list and not into `section_keys`: the sheet is
    /// group-major, and a click that named the schema's order would
    /// select a row above or below the one under the pointer.
    PageRow(usize),
    /// The **control** of the page's row at this index — the checkbox, the combo
    /// or the field.
    ///
    /// A target of its own, for the reason [`Hit::TreeDot`] is one: the control is
    /// drawn inside the row and does something the row does not (it takes the
    /// caret), and the smallest-area rule is what tells the two apart.
    PageControl(usize),
    /// The per-row **Reset** of the page's row at this index.
    ///
    /// A target of its own and **only drawn while the row differs from the
    /// schema's default** — a Reset for a row that is already at its default would
    /// be a button that does nothing. `HitMap` makes it only when the painter draws
    /// it, for that reason.
    PageReset(usize),
    /// The **swatch** of the page's colour row at this index.
    ///
    /// ## A target of its own
    ///
    /// Because the swatch is a **door** and not a picture: the
    /// picker opens from the colour value **and** the swatch,
    /// and one target cannot mean two things. The chip sits inside the row and
    /// beside the field's well, and it is the **smallest** band of the three —
    /// the smallest-area rule gives it its own click, the way [`Hit::TreeDot`]
    /// gets the dot out of the row it sits in. The chip's spot is pushed
    /// **before** the row's, the ordering rule this map's own comment gives.
    PageColourChip(usize),
    /// The **hue band** of the open colour sheet — horizontal, the whole circle
    /// across it.
    ///
    /// A target of its own because it is a control a person presses, drags and
    /// tabs to, and a 2-D value one cannot press is a control that is only a
    /// picture (the forms rule the swatch's sibling [`Hit::PageColourChip`]
    /// keeps). Only ever in the map while the sheet is drawn.
    PageColourHue,
    /// The **saturation/value square** of the open colour sheet — the design's
    /// new 2-D target, keyboard-drivable, with its own accessible node.
    PageColourSquare,
    /// The **hex field** of the open colour sheet — the typed route, kept and
    /// now sitting inside the sheet.
    PageColourHex,
    /// One button of the open colour sheet's foot — **OK · Cancel ·
    /// Reset**. The value and not an index, the reason
    /// [`Hit::SettingsButton`] carries one.
    PageColourButton(crate::settings_page::ColourFoot),
    /// The page's **search field**: a click gives it the caret.
    PageSearch,
    /// The search field's clear (×) button: empties the query.
    PageSearchClear,
    /// The Keyboard section's link that opens the Keybindings dialog.
    PageKeybindings,
    /// The Settings page's **help disclosure**: the
    /// toggle that opens or closes the rows' help.
    PageHelpDisclosure,
    /// A row of the page's **search hits**, by its place in the hits' list.
    ///
    /// A target of its own because the list is drawn **over** the property page: a
    /// click that reached the page behind it would select the row the plate
    /// covers.
    PageHit(usize),
    /// The page's scrollbar, its **up** arrow, its **down** arrow, its rail and its
    /// **thumb** — four targets, because they do four things.
    ///
    /// The thumb is a target of its own and not the rail: the
    /// two gestures differ — the rail pages, the thumb is dragged to where the
    /// pointer is — and the thumb's band is smaller, so the smallest-area rule
    /// gives it its own click.
    PageScrollUp,
    PageScrollDown,
    PageScroll,
    PageScrollThumb,
    /// The **empty space** of the SFTP pane: the rows that are not a row — the
    /// path, the note and everything below the last entry.
    ///
    /// A target of its own because a left click there must give the browser the
    /// keyboard and a right click must open its empty-space menu. It is the
    /// **whole sidebar band** and the rows are smaller areas inside it, so the
    /// smallest-area rule still answers a row.
    SftpEmpty,
    /// A row of the **tunnels panel**.
    ///
    /// An index into the panel's **display order** — the order the panel draws
    /// the rows in — and not into the manager's list: the panel's own order is
    /// the person's, and a row that moved would otherwise answer a click with
    /// another tunnel.
    TunnelRow(usize),
    /// The **action** of a row of the tunnels panel: start the tunnel or stop
    /// it.
    ///
    /// A target of its own and not a click on the row, because the two do
    /// **different** things: the row is read (and selected), the action is
    /// pressed. One target cannot mean two things, and the action is drawn
    /// **inside** the row, so the hit map has to be able to tell them apart.
    TunnelAction(usize, TunnelAction),
    /// The **action** of the tunnels panel's empty state: *Add a tunnel…*.
    ///
    /// A target of its own rather than [`Hit::SidebarEmpty`], because that one
    /// opens the import checklist — a window whose *Tools* tab is empty must
    /// not answer a click on *Add a tunnel…* with the SSH config's hosts.
    TunnelAdd,
    /// The status strip's `⚠ legacy` cell. It does nothing when clicked; it is a
    /// target so that the pointer resting on it gets the tooltip that names the
    /// algorithm, and so that it has an accessible node.
    StatusLegacy,
    /// The status strip's tunnel-count cell: a click opens the Tunnels panel.
    StatusTunnels,
    /// The status strip's `● REC` cell: a click stops the macro recording.
    StatusRecording,
    /// The status strip's `Details` cell: a click opens the **whole** text of
    /// the notes the strip has said.
    StatusDetails,
    /// A row of the **macros panel**.
    ///
    /// An index into the panel's **rows** — the macros it lists — and a click
    /// on it **selects** the macro: *Play* and *Delete* work on the selected
    /// one, and a panel that acted on a macro nobody chose would be a panel
    /// that deletes the wrong file.
    MacroRow(usize),
    /// One of the **macros panel**'s four actions: *Record*, *Stop*, *Play* or
    /// *Delete*.
    ///
    /// A target of its own and not a click on a row, because the two do
    /// **different** things: the row is read (and selected), the action is
    /// pressed.
    MacroAction(MacroAction),
    /// An index into `ChromeState::tabs`.
    Tab(usize),
    /// The **close cross** on tab `usize`, which is a different target from the tab
    /// itself and has to be: the cross is drawn on every tab, so a hit test that
    /// ignored it would make a visible control impossible to press.
    TabClose(usize),
    /// The **left arrow** at the start of the tab strip, drawn only when the tabs do
    /// not fit at their minimum width.
    TabScrollLeft,
    /// The **right arrow** at the end of the tab strip, for the same reason.
    TabScrollRight,
    /// The body (or header) of a **tile** of the grid: a click gives that tab and
    /// its focused pane the keyboard and stays in the grid.
    ///
    /// The value is the **session tab**, the same number the broadcast's set and
    /// `Hit::TileCheck` use — one name for one thing, so the checkbox and the
    /// tile it belongs to cannot disagree about which tab they mean.
    TileBody(usize),
    /// The **Exclude "title" from MultiExec mode** checkbox of a tile: it
    /// toggles exactly that tab's place in the broadcast's selection and does
    /// **not** move the focus — the person is preparing the set, not changing
    /// what they are typing into.
    TileCheck(usize),
    /// The close cross of a tile: the same close the tab's own cross makes.
    TileClose(usize),
    /// The grid's *Exit* button — MultiExec's *Exit multi-execution mode* and the
    /// plain tile view's way back.
    TileExit,
    /// The grid's **left page arrow** — one page back.
    TilePageLeft,
    /// The grid's **right page arrow** — one page forward.
    TilePageRight,
    NewTab,
    /// Opens the local shell choice list in the tab strip.
    ShellChoice,
    /// One local shell choice in the tab-strip list.
    ShellOption(usize),
    /// The Home tab's **Start local terminal** button.
    ///
    /// A target of its own rather than a menu or toolbar button, for two reasons: the
    /// Home tab's content is drawn over the **terminal band**, so the button is
    /// somewhere no toolbar item is; and its action is
    /// [`ChromeAction::NewLocalSession`], so it is a second door onto the same
    /// behaviour rather than a second copy of it.
    HomeStart,
    HomeNewSession,
    HomeRecent(usize),
    HomeRecentClear,
    HomeQuickConnect,
    /// The Home page's **Show hosts** action.
    ///
    /// The way in to the hosts while the sidebar is **closed**: the Home
    /// page's host count cannot promise a double-click in a panel that is not
    /// on screen, so it offers this action instead.
    HomeShowHosts,
    /// The first-run step at this index.
    ///
    /// An index into the **steps the Home page shows**, so a hit and a step are
    /// the same number: the step's own action is
    /// [`crate::onboarding::OnboardingAction`], and the window reads it out of
    /// the same list the painter drew.
    HomeStep(usize),
    /// Mark a first-run step complete.
    HomeStepDone(usize),
    /// Skip one first-run step.
    HomeStepSkip(usize),
    /// Hide the optional guide on future starts.
    ///
    /// A target of its own because it does something **no** step does: it ends
    /// the guide, and it writes the persistent do-not-show choice.
    HomeSkip,
    /// The **action** of the sidebar's empty state.
    ///
    /// The sentence above it says what the panel is for; this is the thing that
    /// fills it, and it is a target of its own because a sentence that names an
    /// action nobody can press is advice, not a way in.
    SidebarEmpty,
    /// The **second** action of the sidebar's empty state: *New session…* —
    /// a host that is in no file at all.
    SidebarEmptyNew,
    /// The terminal grid: keystrokes go to the shell.
    Terminal,
    /// The sidebar's right edge, as a drag handle.
    ///
    /// It is a hit rather than a band only because the pointer over it has to be able to
    /// say what it is over.
    Splitter,
    /// The divider between two panes of a **split**.
    ///
    /// The **value** is the pane index whose entry in the window's split list holds
    /// the cut, so one band, one [`crate::splitter::Splitter`] and one drag answer
    /// the question "which cut is this" without a second geometry.
    ///
    /// Two variants are what lets one function drag each of the two edges while the hit
    /// map can still say which one a click is aimed at.
    PaneDivider(usize),
    /// The terminal's scrollbar: the whole track, thumb and all.
    ///
    /// **The track and not the thumb**, and that is a decision rather than a shortcut. A
    /// 6 px thumb is a small target, and every terminal that ships an overlay scrollbar
    /// makes the whole track the target and puts the thumb's **centre** under the pointer.
    /// [`viewport_for_track_y`] is the arithmetic, and it is shared with the painter's
    /// [`scroll_thumb`] so a bar drawn with the thumb at one place is dragged to that same
    /// place.
    Scrollbar,
    /// The session tree's scrollbar: the whole track. A press on the thumb grabs it
    /// where it was pressed, and a press beside it brings the thumb there.
    TreeScrollbar,
    /// The *↓ N new lines* pill: the window's way back to the live bottom when output
    /// arrived while the reader was somewhere else.
    ///
    /// A target of its own rather than a click on the bar, because it does something the
    /// bar does not: it goes **home**. [`ChromeAction::JumpToBottom`] and `Shift+End` are
    /// that same action, and this is the third door onto it.
    JumpToBottom,
    /// The sidebar's **filter box** — the field the host filter is typed
    /// into.
    ///
    /// The filter had **no** target before this, so a click in the filter's
    /// row fell through to the tree under it — and the person who clicked
    /// their own filter opened a session instead of editing it.
    SidebarFilter,
    /// The search bar's **`.*` switch**.
    ///
    /// The bar shows whether the search is a regular expression; this is the
    /// target that changes it, so the switch is a control and not a label.
    SearchRegex,
    /// The search bar's **`Aa` switch** — case sensitivity.
    SearchCase,
    /// The search bar's **needle** — the text the pattern is typed into.
    ///
    /// A target of its own and not a part of the bar's plate: the needle is
    /// the one control in the bar that is **edited**, and before this it had
    /// no target at all — a click on it fell through to the terminal behind
    /// the bar, and the person's click was a keystroke in their shell.
    SearchNeedle,
    /// The search strip's **`Previous`** button — the match before this one in
    /// the strip's own count, and therefore the **newer** line.
    ///
    /// `Shift+Enter` did this, and nothing on the screen said there was a this.
    SearchPrev,
    /// The search strip's **`Next`** button — the match after this one, the
    /// **older** line, and what `Enter` does.
    SearchNext,
    /// The search strip's **`Close`** button — `Esc`, the only way out that
    /// takes the keyboard back to the shell.
    SearchClose,
    /// A row of the open context menu.
    ///
    /// Only ever produced while the menu is open: a hit test that answered
    /// `ContextItem(3)` for a point where the menu is not drawn would send a click to an
    /// invisible button.
    ContextItem(usize),
    /// A row of the **menu bar's open drop-down**.
    ///
    /// A target of its own and not a reuse of [`Hit::ContextItem`]: the two panels are
    /// drawn in different places, hold different things, and are open at different
    /// times — and one number cannot say which of them a click landed on.
    ///
    /// It is **not** [`Hit::MenuItem`], which is a **label of the bar**: the bar's
    /// labels are seven fixed things and a drop-down's rows are the menu's own.
    MenuRow(usize),
    /// A row of the open context menu's **submenu**.
    ///
    /// A target of its own and not a reuse of [`Hit::ContextItem`]: the two
    /// panels are drawn in different places and hold different things, and one
    /// number cannot say which of them a click landed on.
    ContextSubItem(usize),
    /// The `usize`-th **button of the open panel**, counting every `Buttons` row in row
    /// order.
    ///
    /// ## An **ordinal** and not a `(row, button)` pair
    ///
    /// Because the hit map numbers the panel's buttons as one flat list — it walks the
    /// rows once and the panel is a flat list of controls to a click — and the index
    /// into that list is the only number the two can both produce without a second walk
    /// that can disagree with the first. `crate::modal::Modal::button_at` turns it back
    /// into `(row, button)`, and it is the panel's own function.
    ///
    /// A target of its own rather than a reuse of [`Hit::ContextItem`]: a context menu is
    /// over the window and **closes on any click**, and giving a dialog's button the same
    /// target would make "the menu is open" and "the dialog is open" one question in the
    /// hit map.
    ModalButton(usize),
    /// One of the two **arrows** of a `Select` row: the one that steps the
    /// value **back** (`delta` negative) and the one that steps it
    /// **forward**.
    ///
    /// The **control** of a `Select` row.
    ///
    /// ## A target of its own
    ///
    /// Because a select is a **list** and not a button: a click on it opens
    /// the shared list ([`crate::chrome::Dropdown`]), the same list every
    /// select in the window opens. The stepper's two arrows are gone — a value
    /// that depends on how many times a person pressed an arrow is a value
    /// nobody can predict.
    ///
    /// `row` is the row's index in the **panel's own** rows — not in the
    /// visible page — so the panel can find the row without a second walk.
    ModalSelect {
        /// The row of the panel that holds the select.
        row: usize,
    },
    /// One **item** of a `List` row.
    ///
    /// ## A target of its own
    ///
    /// Because an item is a thing a person clicks and a list is not a button:
    /// a `ModalButton` would have to invent a key for every item of every list,
    /// and the panel's own numbering is a list of **buttons**.
    ///
    /// `row` is the row's index in the **panel's own** rows — not in the visible
    /// page — so the panel can find the row without a second walk, and `index` is
    /// the item's index **in the list**, so a list that is scrolled still says
    /// which item was pressed.
    ModalListItem {
        /// The row of the panel that holds the list.
        row: usize,
        /// Which item, by its index in the list.
        index: usize,
    },
    /// The **scrollbar's thumb** of a `List` row.
    ///
    /// ## A target of its own
    ///
    /// Because the thumb is **draggable**: a press on it puts its centre under
    /// the pointer and the motion that follows scrolls the list, the same
    /// gesture the Settings page's own thumb answers.
    ///
    /// A list that shows eight of its fifty-eight items and says nothing about
    /// the other fifty is a list of eight, and a bar that cannot be pressed is a
    /// picture of a control.
    ModalListScroll {
        /// The row of the panel that holds the list.
        row: usize,
    },
    /// The **title bar** of the open panel — its drag handle.
    ///
    /// ## A target of its own
    ///
    /// Because pressing it does something no row does: it takes hold of the panel
    /// and moves it. It sits **above every row** and is the whole width of the
    /// panel, so without a target of its own a press there would be answered by
    /// the row underneath (or by nothing, and close the panel).
    ///
    /// The bar is also the panel's **name**: its icon, its title and the close
    /// control share the row, and the close control is a smaller target inside it.
    ModalTitleBar,
    /// The **close control** at the right of the panel's title bar.
    ///
    /// ## Why it is the same close path as `Esc`
    ///
    /// Because two controls that close a panel must not answer a waiting worker
    /// differently. The window routes it through the `Esc` path, so a question is
    /// refused exactly as `Esc` refuses it.
    ///
    /// It is pushed into the map **before** [`Hit::ModalTitleBar`], because the
    /// first band that contains the point is the answer and the close control is
    /// drawn inside the bar: the other order would make the close impossible to
    /// press.
    ModalClose,
    /// Toggle the explanatory text for this popup kind.
    ModalHelpToggle,
    /// A **focusable row** of the open panel.
    ///
    /// ## Why a row is a target of its own
    ///
    /// Because a click on a field has to **focus** it — a person who clicks
    /// the text they are going to replace expects the caret to be there, and
    /// the panel that closed on the click was a panel nobody could fill in
    /// with the mouse.
    ///
    /// ## Why only **focusable** rows
    ///
    /// A heading and a line of text are read, not pressed. A target for a row
    /// that cannot take the focus is a click that does nothing, and a click
    /// that does nothing is a control the window has drawn and lied about.
    ///
    /// ## The number is the row's **own** index
    ///
    /// Not the index inside the visible page: the panel's rows are numbered
    /// once, and the page is a window over them — the same numbering
    /// [`Hit::ModalSelectStep`] and [`Hit::ModalListItem`] use.
    ModalRow(usize),
    /// A **column separator** of a table dialog's header: pressing it drags
    /// that column's width, and a double click fits the column to its
    /// content.
    ModalColumnSeparator {
        /// The table's header row.
        row: usize,
        /// The column the separator ends (to its right in LTR).
        column: usize,
    },
    /// A tag chip body in host details; clicking filters by the tag.
    ModalTagFilter(usize, usize),
    /// The remove control of a tag chip in host details.
    ModalTagRemove(usize, usize),
    /// One **tab of the session property sheet's strip**.
    ///
    /// ## Why a tab and not its row's [`Hit::ModalRow`]
    ///
    /// The strip is **one row** (`ModalRow::Tabs`), but its four tabs are four
    /// places a person presses: a click on a tab's name is not a click on the
    /// row, which moves the keyboard. So every tab has a **target of its
    /// own**, and the tabs' spots are pushed into the map **before** the row
    /// bands, because the hit test takes the first band that contains the
    /// point — a row band pushed first would swallow every one of them, the
    /// "drawn in one place, pressed in another" defect this map exists to
    /// prevent.
    ///
    /// ## The number is the tab's place in the model's list
    ///
    /// Not a point: the [`crate::session_sheet::Tab::ALL`] rule's own
    /// ordering, the strip a row carries (`labels`) and behind the same list,
    /// so the sheet that hears this hit hears "the tab the person shows", and
    /// no geometry is in the answer.
    SheetTab(usize),
    /// The session property sheet's strip's **‹ arrow** — the sheet's
    /// **previous part**.
    ///
    /// The four parts of the sheet do not always fit the plate, and when they
    /// do not the strip draws the two arrows that stand at its ends. They are
    /// **targets of their own** for the reason [`Hit::SheetTab`] is: a mark the
    /// window draws and nobody can press is a mark that only looks like a
    /// control.
    ///
    /// The arrow moves the sheet to the part **before** the one it shows, and
    /// the sheet's own cycle rule (the `Ctrl`+`Tab` chord) is the one that
    /// moves it — the pointer and the keyboard are two doors to one answer.
    SheetPrev,
    /// The session property sheet's strip's **› arrow** — the sheet's **next
    /// part**. The twin of [`Hit::SheetPrev`].
    SheetNext,
}

/// Where everything clickable in the window is, in pixels.
///
/// ## Why this exists rather than a hit test that recomputes
///
/// A hit test that repeats the painter's arithmetic is a **second copy of it**,
/// and this project has already paid for one duplicate helper costing a day of
/// debugging (`read_until` in the ptyx tests, where the copy treated
/// `WouldBlock` as an end). A button drawn at `x` and hit-tested at `x + 4` is a
/// window where clicking a button does nothing, and nothing about a screenshot
/// reveals it.
///
/// So the geometry is computed **once**, here, and both the painter and the click
/// handler read it. The painter cannot draw a button the map does not know about,
/// because it draws from the map.
///
/// The cost is that this function needs the font — a button is as wide as its
/// label — and so [`crate::app`] builds the map once per frame and keeps it.
#[derive(Debug, Clone, PartialEq)]
pub struct HitMap {
    /// How far the session tree is scrolled, in **pixels**, never negative.
    ///
    /// Here and not in [`ChromeState`] for a reason: the map is the **single source of
    /// the window's geometry**, and a scroll offset is geometry. Putting it here means
    /// the painter and the click handler cannot disagree about which row is under the
    /// mouse — the one thing that matters when a wheel event and a click arrive a few
    /// milliseconds apart.
    ///
    /// It is **state** and not a setting: it is where the person has scrolled to, not
    /// something a configuration file decides. Without it the tree is a **trap** — 81
    /// sessions, 25 of them on screen, and no way to reach the other 56. The scrollbar
    /// was drawn and nothing scrolled it.
    pub tree_scroll: f32,
    pub menu: Vec<Spot>,
    pub toolbar: Vec<Spot>,
    /// The four tabs in the strip at the left edge, in `SIDE_TABS` order.
    ///
    /// A **list** and not an `Option`, because the strip is four targets and a hidden
    /// strip is an empty list rather than an absent one — the same answer `tabs` gives
    /// for a tab bar with no tabs in it.
    pub side_tabs: Vec<Spot>,
    /// The sidebar's splitter, or `None` when there is no sidebar to drag.
    pub splitter: Option<Spot>,
    /// Every pane divider, in pane order.
    ///
    /// **A list and not an `Option`**, for the reason `side_tabs` is one: three
    /// columns have two dividers, and "which one" is a number the hit test and the
    /// drag both need. Empty in a window with no split, which is a state a test can
    /// build and a window reaches every time somebody opens one tab.
    pub dividers: Vec<Spot>,
    pub tree_rows: Vec<Spot>,
    /// The rows of the **SFTP pane**.
    ///
    /// **A list and not an `Option`**, for the reason `tree_rows` is one: a
    /// pane with no rows is an empty list, and a target for a row that is not
    /// drawn is a click that does nothing.
    pub sftp_rows: Vec<Spot>,
    /// The browser's empty space, or `None` when the tab is not showing.
    pub sftp_empty: Option<Spot>,
    /// The browser's **path field**, or `None` when the tab is not showing.
    pub sftp_path: Option<Spot>,
    /// The five buttons of the browser's **compact toolbar**, in
    /// [`SFTP_TOOLS`] order. Empty when the tab is not showing.
    pub sftp_tools: Vec<Spot>,
    /// The path box's arrow, the column headings and their separators.
    pub sftp_extras: Vec<Spot>,
    /// The buttons of the browser's **state block** (a failed listing) and the
    /// slow-listing row's Cancel.
    pub sftp_state_buttons: Vec<Spot>,
    /// The rows of the **tunnels panel**, in the panel's own display order.
    ///
    /// **A list and not an `Option`**, for the reason `tree_rows` is one: a
    /// panel with no tunnels is an empty list, and a target for a row that is
    /// not drawn is a click that does nothing.
    pub tunnel_rows: Vec<TunnelRowSpot>,
    /// The **action** of the tunnels panel's empty state — *Add a tunnel…* — or
    /// `None` when the panel is not empty.
    ///
    /// `None` for the same reason `home_start` is: a target for something that
    /// is not drawn is a click that does nothing.
    pub tunnel_add: Option<Spot>,
    /// The status strip's side cells that are targets (`⚠ legacy`, the tunnel
    /// count): the **same bands** the painter drew them in
    /// ([`status_side_cells`]).
    pub status_cells: Vec<Spot>,
    /// The rows of the **macros panel** — the macros this machine has.
    ///
    /// **A list and not an `Option`**, for the reason `tree_rows` is one: a
    /// panel with no macros is an empty list, and a target for a row that is
    /// not drawn is a click that does nothing.
    pub macro_rows: Vec<Spot>,
    /// The **four actions** of the macros panel — *Record*, *Stop*, *Play* and
    /// *Delete*.
    ///
    /// **A list and not an `Option`**, for the reason `side_tabs` is one: the
    /// four are four targets, and a hidden one is an absent one.
    pub macro_actions: Vec<Spot>,
    /// The **action** of the macros panel's empty state — *Record a macro…* —
    /// or `None` when the panel has macros.
    ///
    /// A target of its own rather than [`Hit::SidebarEmpty`], because that one
    /// opens the import checklist — a window whose *Macros* tab is empty must
    /// not answer a click on *Record a macro…* with the SSH config's hosts.
    pub macro_add: Option<Spot>,
    /// The **live dots** of the tree rows whose session is open.
    ///
    /// A **list** and not spots mixed into `tree_rows`, for the reason
    /// `tab_closes` is one: the dot is smaller than the row it sits in, and
    /// `hit_test` takes the smallest band — so the two have to be told apart
    /// before the tie-break is applied.
    pub tree_dots: Vec<Spot>,
    /// The **badges** of the tree rows.
    ///
    /// A **list** and not spots mixed into `tree_rows`, for the reason
    /// `tree_dots` is one: a badge is smaller than the row it sits in, and
    /// `hit_test` takes the smallest band — so the two have to be told apart
    /// before the tie-break is applied.
    pub tree_badges: Vec<Spot>,
    pub tree_tags: Vec<Spot>,
    /// The **twisties** of the folder rows — the triangle a person clicks to open or close
    /// a folder.
    ///
    /// A **list** and not spots mixed into `tree_rows`, for the reason `tree_dots` is one:
    /// the triangle is smaller than the row it sits in, and `hit_test` takes the smallest
    /// band. Its hit is [`Hit::TreeRow`] — the **same** hit as the row — because a
    /// folder's twisty does what the whole row does. A variant of its own would be an arm
    /// the application had to learn for no new behaviour; the band here is what makes the
    /// triangle's own geometry the map's, and the painter draws from it.
    pub tree_twisties: Vec<Spot>,
    /// The open context menu's rows. Empty when it is closed.
    ///
    /// Part of the map and not a separate lookup, for the reason this struct's own doc gives:
    /// the map is the **single source of the window's geometry**, and a menu whose rows were
    /// computed a second time for clicking would eventually disagree with the rows that were
    /// drawn — and a click that lands on the wrong row of an 18-row menu is very hard to
    /// notice and very annoying to use.
    pub context_rows: Vec<Spot>,
    /// The open **menu bar drop-down**'s rows. Empty when it is closed.
    ///
    /// Part of the map and not a separate lookup, for the reason this struct's own doc
    /// gives: the map is the **single source of the window's geometry**, and a drop-down
    /// whose rows were computed a second time for clicking would eventually disagree
    /// with the rows that were drawn.
    pub menu_rows: Vec<Spot>,
    pub tabs: Vec<Spot>,
    /// One entry per tab: the close cross, as its **own** target.
    ///
    /// A separate list rather than spots mixed into `tabs`, because `hit_test` picks
    /// the smallest matching band and the cross is smaller than the tab. Putting both
    /// in one list would work and would make the winner depend on a tie-break the
    /// reader has to know about; here the geometry says it on its own.
    pub tab_closes: Vec<Spot>,
    /// The strip's **left scroll arrow**, or `None` when the tabs fit.
    ///
    /// `None` rather than a hidden target for the reason `home_start` is an
    /// `Option`: a control that is not drawn must not be clickable, and the arrow is
    /// only drawn while the strip overflows.
    pub tab_scroll_left: Option<Spot>,
    /// The strip's **right scroll arrow**, or `None` when the tabs fit.
    pub tab_scroll_right: Option<Spot>,
    /// The **session tab** the strip's scroll window starts at, clamped.
    ///
    /// The map is the single source of the window's geometry (see
    /// [`Self::tree_scroll`]), so the clamped value lives here and the wheel and the
    /// arrows read it back: a painter that scrolled from an unclamped number would
    /// show a window the hit map does not know about.
    pub tab_scroll: usize,
    /// The furthest the strip may scroll — the window that shows the **last** tab.
    ///
    /// Zero when the tabs fit, which is also what makes [`Self::tab_scroll_left`]
    /// `None`: the two are the same fact and are written from the same plan.
    pub tab_scroll_max: usize,
    /// The **tiles** of the grid, in slot order. Empty in the ordinary
    /// window, and empty is also the answer before the first frame — the same
    /// shape every other list here has.
    pub tiles: Vec<Spot>,
    /// The tiles' **exclusion checkboxes**, one per tile, each smaller than the
    /// tile it sits in — so the smallest-area rule gives the click to it.
    pub tile_checks: Vec<Spot>,
    /// The tiles' **close crosses**, each inside its tile's header.
    pub tile_closes: Vec<Spot>,
    /// The grid's *Exit* button, or `None` in the ordinary window.
    pub tile_exit: Option<Spot>,
    /// The grid's **page arrows**, or `None` when one page holds every tab.
    ///
    /// The same shape the strip's own arrows have, and for the same reason: a
    /// control that is not drawn must not be clickable.
    pub tile_page_left: Option<Spot>,
    /// The grid's right page arrow, or `None` on one page.
    pub tile_page_right: Option<Spot>,
    pub new_tab: Option<Spot>,
    /// The tab strip's shell selector and its option rows.
    pub shell_choice: Option<Spot>,
    pub shell_options: Vec<Spot>,
    /// The Home tab's start button, or `None` when the Home tab is not what is being
    /// shown.
    ///
    /// An `Option` for the same reason `context_rows` is a list that is empty rather
    /// than absent: the button exists in one tab's content and does not exist in the
    /// others, and a hit test that answered `HomeStart` for a pixel where nothing is
    /// drawn would send a click to an invisible button.
    pub home_start: Option<Spot>,
    pub home_new_session: Option<Spot>,
    pub home_recent: Vec<Spot>,
    pub home_recent_clear: Option<Spot>,
    pub home_quick_connect: Option<Spot>,
    /// The Home page's **Show hosts** action, while the sidebar is closed.
    pub home_show_hosts: Option<Spot>,
    /// The **first-run steps** on the Home page, one per step.
    ///
    /// A **list**, for the reason `side_tabs` is one: there are three of them,
    /// and "which one" is a number the hit test needs.
    pub home_steps: Vec<Spot>,
    /// The Done controls for the first-run steps.
    pub home_step_done: Vec<Spot>,
    /// The Skip controls for the first-run steps.
    pub home_step_skip: Vec<Spot>,
    /// The line that dismisses the first-run steps, or `None` when there are none.
    pub home_skip: Option<Spot>,
    /// The sidebar's empty state's **action**, or `None` when there is none.
    ///
    /// `None` for a panel that does not exist yet: there is nothing to press, and
    /// a target for something that is not drawn is a click that does nothing.
    pub sidebar_empty: Option<Spot>,
    /// The **second** action of the sidebar's empty state: *New session…*
    /// beside *Import from SSH config…*.
    pub sidebar_empty_new: Option<Spot>,
    /// The terminal's scrollbar track, or `None` when there is nothing to scroll or
    /// `terminal.scrollbar` says it is not drawn.
    ///
    /// `None` for the same reason `home_start` is: a target for something that is not
    /// drawn is a click that does nothing, and the fade means the bar is usually not there.
    pub scrollbar: Option<Spot>,
    /// The *↓ N new lines* pill, or `None` when nothing arrived while the reader was away.
    pub new_lines_pill: Option<Spot>,
    /// The search bar's **`.*` switch** — the regular-expression mode — or
    /// `None` when the bar is closed.
    ///
    /// `None` while the bar is closed, for the reason every other target here
    /// is `None` when its control is not drawn.
    pub search_regex: Option<Spot>,
    /// The search bar's **`Aa` switch** — case sensitivity — or `None` when the
    /// bar is closed.
    pub search_case: Option<Spot>,
    /// The search bar's **needle** — the text the pattern is typed into — or
    /// `None` when the bar is closed.
    ///
    /// The needle was **drawn** and had no target, so a click on it fell
    /// through to the terminal behind the bar: a person who clicked in their
    /// own pattern typed into their shell instead.
    pub search_needle: Option<Spot>,
    /// The search strip's **`Previous`** button — or `None` when the strip is
    /// closed.
    pub search_prev: Option<Spot>,
    /// The search strip's **`Next`** button.
    pub search_next: Option<Spot>,
    /// The search strip's **`Close`** button.
    pub search_close: Option<Spot>,
    /// The sidebar's **filter box** — or `None` when the filter is closed.
    pub sidebar_filter: Option<Spot>,
    /// The sidebar's **transfer line**, while anything is queued.
    pub sidebar_transfers: Option<Spot>,
    /// The session tree's scrollbar track, or `None` when every row fits.
    pub tree_scrollbar: Option<Spot>,
    /// The thumb inside [`Self::tree_scrollbar`]: what the painter draws and what a
    /// drag grabs.
    pub tree_thumb: Option<Band>,
    /// Every **control** of the open panel: its buttons, in the order
    /// [`Hit::ModalButton`] numbers them, and the two arrows of every
    /// [`crate::modal::ModalRow::Select`] row.
    ///
    /// **A list and not an `Option`**, for the reason `context_rows` is one: a dialog
    /// without buttons and a dialog with none visible are the same answer — an empty
    /// list — and a target for a button that is not drawn is a click that does
    /// nothing.
    ///
    /// ## Why the select's arrows are in **this** list
    ///
    /// Because [`HitMap`] cannot grow a field without every construction of it
    /// growing one too, and the window builds an empty map in `app.rs`.
    /// The list is "the panel's targets", and the
    /// arrows are the panel's targets: they are drawn over the window, they are
    /// pressed with the pointer, and they carry a hit of their own so the
    /// window can tell "step back" from "step forward".
    pub modal_buttons: Vec<Spot>,
    /// Every target of the **Settings page**, when its tab is what is showing: its
    /// category tabs, its rows, their controls, their Resets, its search field and
    /// hits, its scrollbar and its three foot buttons.
    ///
    /// **One list** and not eight fields, because they are all page targets and
    /// none of them overlaps another window control: the page covers the terminal
    /// band, and a target for a control that is not drawn would be a click that
    /// does nothing — which is why the list is built from the **same** layout the
    /// painter draws, and is empty when the page is not showing.
    pub settings_hits: Vec<Spot>,
    /// Every target of the **Files page**, when its tab is what is showing:
    /// the two panes' rows, the toolbar's buttons, the queue's rows and the
    /// queue's own buttons.
    ///
    /// **One list** for the reason `settings_hits` is one: they are all page
    /// targets, they are drawn over the terminal band, and a target for
    /// something that is not drawn would be a click that does nothing.
    pub files_hits: Vec<Spot>,
    /// Every target of the **Help page**, when its tab is what is showing:
    /// its search field, its rows and the link to the build's facts.
    ///
    /// **One list** for the reason `files_hits` is one: they are all page
    /// targets, they are drawn over the terminal band, and a target for
    /// something that is not drawn would be a click that does nothing.
    pub help_hits: Vec<Spot>,
    /// Every target of the **Diagnostics page**, when its tab is what is
    /// showing: its rows and its foot's two buttons.
    pub diagnostics_hits: Vec<Spot>,
    /// Every target of the **Commands page**, when its tab is what is
    /// showing.
    pub commands_hits: Vec<Spot>,
    /// Every target of the **Hosts page**, when its tab is what is showing:
    /// its rows, its filter field and its foot's buttons.
    pub hosts_hits: Vec<Spot>,
    /// Every target of the **Keybindings page**, when its tab is what is
    /// showing: its rows, its search field and its foot's buttons.
    pub keybindings_hits: Vec<Spot>,
    /// Every **notice**, while one is on the screen.
    pub notices_hits: Vec<Spot>,
    /// Every target of the **form page**, when its tab is what is showing: its
    /// rows, its buttons and the two controls inside a row.
    ///
    /// **One list** for the reason the other pages' are one: they are all page
    /// targets, they are drawn over the terminal band, and a target for
    /// something that is not drawn would be a click that does nothing.
    pub form_hits: Vec<Spot>,
    /// The **page's own close control**, when a page is what is showing.
    ///
    /// **One** target and not one per page: only one page shows at a time, and
    /// the rule is the same for all of them — the `✕` in the page's header
    /// closes the page.
    pub page_close: Option<Spot>,
    pub terminal: Spot,
}
impl HitMap {
    /// A map with nothing in it, scrolled by `tree_scroll` pixels: the starting
    /// point of [`hit_map`] and of a dialog window's own map.
    pub fn blank(tree_scroll: f32, terminal: Band) -> HitMap {
        HitMap {
            tree_scroll: tree_scroll.max(0.0),
            menu: Vec::new(),
            toolbar: Vec::new(),
            side_tabs: Vec::new(),
            splitter: None,
            dividers: Vec::new(),
            tree_rows: Vec::new(),
            sftp_rows: Vec::new(),
            sftp_empty: None,
            sftp_path: None,
            sftp_tools: Vec::new(),
            sftp_extras: Vec::new(),
            sftp_state_buttons: Vec::new(),
            tunnel_rows: Vec::new(),
            macro_rows: Vec::new(),
            macro_actions: Vec::new(),
            macro_add: None,
            tunnel_add: None,
            status_cells: Vec::new(),
            tree_dots: Vec::new(),
            tree_badges: Vec::new(),
            tree_tags: Vec::new(),
            tree_twisties: Vec::new(),
            context_rows: Vec::new(),
            menu_rows: Vec::new(),
            tabs: Vec::new(),
            tab_closes: Vec::new(),
            tab_scroll_left: None,
            tab_scroll_right: None,
            tab_scroll: 0,
            tab_scroll_max: 0,
            tiles: Vec::new(),
            tile_checks: Vec::new(),
            tile_closes: Vec::new(),
            tile_exit: None,
            tile_page_left: None,
            tile_page_right: None,
            new_tab: None,
            shell_choice: None,
            shell_options: Vec::new(),
            home_start: None,
            home_new_session: None,
            home_recent: Vec::new(),
            home_recent_clear: None,
            home_quick_connect: None,
            home_show_hosts: None,
            home_steps: Vec::new(),
            home_step_done: Vec::new(),
            home_step_skip: Vec::new(),
            home_skip: None,
            sidebar_empty: None,
            sidebar_empty_new: None,
            scrollbar: None,
            new_lines_pill: None,
            search_regex: None,
            search_case: None,
            search_needle: None,
            search_prev: None,
            search_next: None,
            search_close: None,
            sidebar_filter: None,
            sidebar_transfers: None,
            tree_scrollbar: None,
            tree_thumb: None,
            modal_buttons: Vec::new(),
            settings_hits: Vec::new(),
            files_hits: Vec::new(),
            help_hits: Vec::new(),
            diagnostics_hits: Vec::new(),
            commands_hits: Vec::new(),
            hosts_hits: Vec::new(),
            keybindings_hits: Vec::new(),
            // The **form page**'s targets: none before the first frame, for the
            // same reason every other list here is empty rather than absent.
            form_hits: Vec::new(),
            notices_hits: Vec::new(),
            page_close: None,
            terminal: Spot {
                hit: Hit::Terminal,
                band: terminal,
            },
        }
    }

    /// The first spot containing `(x, y)`, or [`Hit::Nothing`].
    ///
    /// The order of the search is the order of the checks below and it is
    /// deliberate: **the smallest band wins**, so a row inside the sidebar cannot
    /// steal a click meant for the terminal beside it. Checking the terminal first
    /// — because it is the biggest — is the obvious mistake and it is why the bands
    /// are tested in the order they are drawn, top to bottom.
    ///
    /// ## The floating panels come **first**, and not by area
    ///
    /// A panel — the context menu, the menu bar's drop-down, a dialog — is drawn
    /// **over** the chrome, so a button underneath it must not answer a click that
    /// was aimed at the panel. The smallest-area rule cannot do that: a drop-down's
    /// row is as wide as the panel, and the toolbar's button under it is much
    /// smaller, so the rule handed the click to the **toolbar**. That is not a
    /// corner case — a menu bar's menus drop **over** the toolbar, which is what
    /// every other application does.
    ///
    /// The same defect was in the context menu's rows before this, and it is the
    /// reason the panels are a separate check rather than another entry in the
    /// candidate list.
    pub fn hit_test(&self, x: f32, y: f32) -> Hit {
        self.hit_test_band(x, y).0
    }

    /// [`HitMap::hit_test`], and the **band** of the control it found: the
    /// rectangle a tooltip must keep clear of.
    pub fn hit_test_band(&self, x: f32, y: f32) -> (Hit, Option<Band>) {
        // The **panels** first: the first one that contains the point is the answer,
        // and they never overlap each other — the window closes one when it opens
        // another.
        for spot in self
            .context_rows
            .iter()
            .chain(self.menu_rows.iter())
            .chain(self.shell_options.iter())
            .chain(self.modal_buttons.iter())
        {
            if contains(&spot.band, x, y) {
                return (spot.hit, Some(spot.band));
            }
        }
        let mut candidates: Vec<&Spot> = Vec::new();
        candidates.extend(self.menu.iter());
        candidates.extend(self.toolbar.iter());
        candidates.extend(self.side_tabs.iter());
        if let Some(s) = &self.splitter {
            candidates.push(s);
        }
        // The pane dividers. **Before the terminal below** and for the reason the Home
        // button is one: a divider is drawn over the two grids it separates, and a click
        // on it that reached the shell instead would type into a pane whose edge the
        // person was in the middle of moving.
        candidates.extend(self.dividers.iter());
        candidates.extend(self.tabs.iter());
        if let Some(s) = &self.shell_choice {
            candidates.push(s);
        }
        // The Home page's start button sits **over the terminal**, and the terminal is
        // the fallback below, so it has to be a candidate or a click on it would be
        // answered `Terminal` — a button that types into the shell behind it.
        if let Some(s) = &self.home_start {
            candidates.push(s);
        }
        if let Some(s) = &self.home_new_session {
            candidates.push(s);
        }
        candidates.extend(self.home_recent.iter());
        if let Some(s) = &self.home_recent_clear {
            candidates.push(s);
        }
        if let Some(s) = &self.home_quick_connect {
            candidates.push(s);
        }
        if let Some(s) = &self.home_show_hosts {
            candidates.push(s);
        }
        // The Home page's **first-run steps** and the line that dismisses them.
        // They are drawn over the terminal, so they are candidates here for the
        // reason the start button is: a click on a step that reached the shell
        // instead would type into the terminal behind it.
        candidates.extend(self.home_steps.iter());
        candidates.extend(self.home_step_done.iter());
        candidates.extend(self.home_step_skip.iter());
        if let Some(s) = &self.home_skip {
            candidates.push(s);
        }
        // The sidebar's empty state's action. It sits inside the sidebar, where
        // no tree row is, and it is a candidate for the same reason the tree rows
        // are: a click on it that reached nothing would be a click that did
        // nothing.
        if let Some(s) = &self.sidebar_empty {
            candidates.push(s);
        }
        // The empty sidebar's **second** action — *New session…*. A control that
        // is drawn and is not a candidate is the defect `tab_close.rs` found for
        // the tab crosses, one state further along.
        if let Some(s) = &self.sidebar_empty_new {
            candidates.push(s);
        }
        // The terminal's scrollbar and its pill. Both are candidates **before** the
        // terminal below, for the reason the Home button is: both are drawn over the
        // grid, and a click on the pill that reached the shell instead would type
        // into a terminal the person was reading history in.
        if let Some(s) = &self.new_lines_pill {
            candidates.push(s);
        }
        // The search bar's two switches. They sit **over** the terminal band, so
        // without this line a click on one would type into the shell behind it —
        // the defect the Home button's own comment describes.
        if let Some(s) = &self.search_regex {
            candidates.push(s);
        }
        if let Some(s) = &self.search_case {
            candidates.push(s);
        }
        // The search bar's **needle**, for the same reason: it is drawn over the
        // terminal band, and a click on it that reached the shell would type the
        // person's pattern into their terminal.
        if let Some(s) = &self.search_needle {
            candidates.push(s);
        }
        // The search strip's **three buttons**, for the same reason as the needle:
        // they are drawn over the grid, and a click on `Close` that reached the
        // shell would be a click that typed instead of closing.
        if let Some(s) = &self.search_prev {
            candidates.push(s);
        }
        if let Some(s) = &self.search_next {
            candidates.push(s);
        }
        if let Some(s) = &self.search_close {
            candidates.push(s);
        }
        // The sidebar's **filter box**: it is the band's first row, and a
        // click on it that reached the tree under it would open a session
        // instead of editing the filter.
        if let Some(s) = &self.sidebar_filter {
            candidates.push(s);
        }
        if let Some(s) = &self.sidebar_transfers {
            candidates.push(s);
        }
        if let Some(s) = &self.tree_scrollbar {
            candidates.push(s);
        }
        if let Some(s) = &self.scrollbar {
            candidates.push(s);
        }
        // The **Settings page**'s targets. Every one of them is drawn over the
        // terminal band, so without this line a click on the page's OK would type
        // into the shell behind it — the defect the Home button's own comment
        // describes, one page further along.
        candidates.extend(self.settings_hits.iter());
        // The **Files page**'s targets. They are drawn over the terminal band,
        // so without this line a click on the page's row would type into the
        // shell behind it — the defect the Settings page's own line above
        // describes, one page further along.
        candidates.extend(self.files_hits.iter());
        // The **Help page**'s targets, for the same reason as the two pages
        // above: they are drawn over the terminal band, and a click on the
        // page's row must not type into the shell behind it.
        candidates.extend(self.help_hits.iter());
        // The **Diagnostics page**'s targets, for the same reason as the
        // three pages above: they are drawn over the terminal band, and a
        // click on the page's row must not type into the shell behind it.
        candidates.extend(self.diagnostics_hits.iter());
        // The **Commands page**'s targets, for the same reason as the four
        // pages above: they are drawn over the terminal band, and a click
        // on the page's row must not type into the shell behind it.
        candidates.extend(self.commands_hits.iter());
        // The **Hosts page**'s targets, for the same reason as the pages
        // above: they are drawn over the terminal band, and a click on the
        // page's row must not type into the shell behind it.
        candidates.extend(self.hosts_hits.iter());
        // The **Keybindings page**'s targets, for the same reason as the
        // pages above.
        candidates.extend(self.keybindings_hits.iter());
        // The **notices**: they are drawn over the terminal band, and a click
        // on one must reach the notice and not the shell behind it.
        candidates.extend(self.notices_hits.iter());
        // The **page's close control**: it is drawn over the terminal band, in
        // the page's own header, and a click on it must reach the control and
        // not the shell behind it. The cross's area is smaller than the page's
        // own targets, so the smallest-area rule decides between them.
        if let Some(s) = &self.page_close {
            candidates.push(s);
        }
        // The **form page**'s targets: the rows, the buttons and the
        // controls inside a row — all of them drawn over the terminal band,
        // and all of them smaller than the page's own band.
        candidates.extend(self.form_hits.iter());
        // The close crosses are candidates **too**, and the smallest-area rule is what
        // decides between them and the tabs they sit inside. Leaving this line out is
        // what the first run of `tab_close.rs` found: the crosses were built, drawn and
        // clickable in appearance, and `hit_test` never mentioned them — so every
        // click on a cross switched tabs instead. The cross's area is smaller than the
        // tab's, so adding it here is sufficient; nothing else has to change.
        candidates.extend(self.tab_closes.iter());
        // The strip's **scroll arrows**. They sit in the strip's own band, beside the
        // tabs and under the new-tab button, and a click on one that reached nothing
        // would be a control that does nothing.
        if let Some(s) = &self.tab_scroll_left {
            candidates.push(s);
        }
        if let Some(s) = &self.tab_scroll_right {
            candidates.push(s);
        }
        if let Some(s) = &self.new_tab {
            candidates.push(s);
        }
        // The **grid's** controls: the tiles themselves, their checkboxes and
        // crosses, the page arrows and *Exit*. The tiles' bands are over the
        // terminal, so without these a click on a tile would type into the tile
        // the keyboard happened to be in — the defect the Home button's own
        // comment describes. The checkbox and the cross are smaller than the tile
        // they sit in, so the smallest-area rule gives each its own click.
        candidates.extend(self.tiles.iter());
        candidates.extend(self.tile_checks.iter());
        candidates.extend(self.tile_closes.iter());
        if let Some(s) = &self.tile_page_left {
            candidates.push(s);
        }
        if let Some(s) = &self.tile_page_right {
            candidates.push(s);
        }
        if let Some(s) = &self.tile_exit {
            candidates.push(s);
        }
        candidates.extend(self.tree_rows.iter());
        // The **SFTP pane**'s rows, for the reason the tree's rows are
        // candidates: a row that is drawn and is not clickable is a row that
        // does nothing.
        candidates.extend(self.sftp_rows.iter());
        // The **path field** and the **toolbar buttons**: both are smaller than
        // the browser's empty space, and both are controls that must answer
        // before it. The path is the whole line and a button is a fifth of it;
        // neither overlaps a row.
        if let Some(s) = &self.sftp_path {
            candidates.push(s);
        }
        candidates.extend(self.sftp_tools.iter());
        candidates.extend(self.sftp_extras.iter());
        candidates.extend(self.sftp_state_buttons.iter());
        // The browser's empty space, after its rows: its band is the whole
        // sidebar, so the rows' smaller areas still win the smallest-area
        // rule. It is a candidate at all because a click on the path or the
        // note must be the browser's and not the terminal's.
        if let Some(s) = &self.sftp_empty {
            candidates.push(s);
        }
        // The **tunnels panel**'s rows and their actions, for the same reason.
        // The **action** is the smaller of the two, so the smallest-area rule
        // below is what decides between the button and the text it sits in —
        // the button is drawn inside the row.
        for row in &self.tunnel_rows {
            candidates.push(&row.text);
            candidates.push(&row.action);
        }
        // The tunnels panel's empty-state action — *Add a tunnel…*. It
        // stands where no tunnel row is, and a click on it that reached
        // nothing would be a click that did nothing.
        if let Some(s) = &self.tunnel_add {
            candidates.push(s);
        }
        // The status strip's cells that are targets, so the pointer resting on
        // one is not "the terminal".
        candidates.extend(self.status_cells.iter());
        // The **macros panel**'s rows and its four actions, for the same
        // reason the tunnels panel's are candidates: a control that is drawn
        // and is not clickable is a control that does nothing.
        candidates.extend(self.macro_rows.iter());
        candidates.extend(self.macro_actions.iter());
        if let Some(s) = &self.macro_add {
            candidates.push(s);
        }
        // The **live dots** are candidates too, and the smallest-area rule is
        // what decides between them and the rows they sit in: the dot is 6 px
        // across and the row is the width of the sidebar. Leaving this line out
        // is the defect `tab_close.rs` found for the crosses — a control that
        // is drawn, is clickable in appearance, and is never mentioned by the
        // hit test.
        candidates.extend(self.tree_dots.iter());
        // The **badges** are candidates too, and for the same reason: a badge is
        // smaller than the row it sits in, and the smallest-area rule is what
        // decides between them.
        candidates.extend(self.tree_badges.iter());
        candidates.extend(self.tree_tags.iter());
        // The **twisties** are the folder row's own triangle. The hit is the row's, so this
        // line changes no answer — it makes the triangle's band the band the map carries,
        // which is what the painter draws from. Leaving it out would be the defect
        // `tab_close.rs` found for the crosses: a mark whose geometry the map never holds.
        candidates.extend(self.tree_twisties.iter());
        // The panels were checked **above**, before the chrome — they are drawn over
        // it and must answer first. The smallest-area rule below is for the chrome.

        let mut best: Option<(f32, Hit, Band)> = None;
        for spot in candidates {
            if contains(&spot.band, x, y) {
                let area = spot.band.w * spot.band.h;
                if best.is_none_or(|(a, _, _)| area < a) {
                    best = Some((area, spot.hit, spot.band));
                }
            }
        }
        if let Some((_, hit, band)) = best {
            return (hit, Some(band));
        }
        if contains(&self.terminal.band, x, y) {
            (Hit::Terminal, Some(self.terminal.band))
        } else {
            (Hit::Nothing, None)
        }
    }

    /// Every hit this map knows about, in the order the bands are checked.
    ///
    /// ## The context menu's rows belong here, and did not
    ///
    /// So "every hit this map knows about" was not true of it, and the only thing that
    /// reads it is exactly the kind of reader that would draw a control from it:
    /// `tests/look.rs::every_interactive_hit_has_a_hover_a_pressed_and_a_focus_look`
    /// walks it to check that every interactive target has a hover, and it reported
    /// eighteen menu rows as "can be hit in a full window but this window's map
    /// produces none of them".
    pub fn spots(&self) -> Vec<Hit> {
        let mut out: Vec<Hit> = self.menu.iter().map(|s| s.hit).collect();
        out.extend(self.toolbar.iter().map(|s| s.hit));
        out.extend(self.side_tabs.iter().map(|s| s.hit));
        if let Some(s) = &self.splitter {
            out.push(s.hit);
        }
        out.extend(self.dividers.iter().map(|s| s.hit));
        out.extend(self.tabs.iter().map(|s| s.hit));
        out.extend(self.tab_closes.iter().map(|s| s.hit));
        if let Some(s) = &self.tab_scroll_left {
            out.push(s.hit);
        }
        if let Some(s) = &self.tab_scroll_right {
            out.push(s.hit);
        }
        if let Some(s) = &self.new_tab {
            out.push(s.hit);
        }
        if let Some(s) = &self.home_start {
            out.push(s.hit);
        }
        if let Some(s) = &self.home_new_session {
            out.push(s.hit);
        }
        out.extend(self.home_recent.iter().map(|s| s.hit));
        if let Some(s) = &self.home_recent_clear {
            out.push(s.hit);
        }
        if let Some(s) = &self.home_quick_connect {
            out.push(s.hit);
        }
        if let Some(s) = &self.home_show_hosts {
            out.push(s.hit);
        }
        // The first-run steps and the line that dismisses them, in the same place
        // and for the same reason as the start button above.
        out.extend(self.home_steps.iter().map(|s| s.hit));
        out.extend(self.home_step_done.iter().map(|s| s.hit));
        out.extend(self.home_step_skip.iter().map(|s| s.hit));
        if let Some(s) = &self.home_skip {
            out.push(s.hit);
        }
        // The sidebar's empty state's action, beside the tree rows it stands in
        // for.
        if let Some(s) = &self.sidebar_empty {
            out.push(s.hit);
        }
        // The empty sidebar's second action, *New session…*: "every hit this map
        // knows about" was not true of it, which is what `hit_test` forgetting
        // it looked like from this side of the map.
        if let Some(s) = &self.sidebar_empty_new {
            out.push(s.hit);
        }
        // After the Home button and **before the terminal**, because that is the order
        // `hit_test` checks them in and the doc comment above promises it.
        if let Some(s) = &self.new_lines_pill {
            out.push(s.hit);
        }
        if let Some(s) = &self.scrollbar {
            out.push(s.hit);
        }
        out.extend(self.tree_rows.iter().map(|s| s.hit));
        // The **SFTP browser's** path field and its five buttons: every
        // control the map builds is in this list, which is what
        // `tests/look.rs` walks for a hover look.
        if let Some(s) = &self.sftp_path {
            out.push(s.hit);
        }
        out.extend(self.sftp_tools.iter().map(|s| s.hit));
        out.extend(self.sftp_extras.iter().map(|s| s.hit));
        out.extend(self.sftp_state_buttons.iter().map(|s| s.hit));
        out.extend(self.sftp_rows.iter().map(|s| s.hit));
        // The **live dots**, with the tree rows they belong to.
        out.extend(self.tree_dots.iter().map(|s| s.hit));
        out.extend(self.tree_badges.iter().map(|s| s.hit));
        out.extend(self.tree_tags.iter().map(|s| s.hit));
        out.extend(self.tree_twisties.iter().map(|s| s.hit));
        // The **tunnels panel**'s rows and their actions, beside the SFTP
        // pane's rows they stand in for.
        for row in &self.tunnel_rows {
            out.push(row.text.hit);
            out.push(row.action.hit);
        }
        if let Some(s) = &self.tunnel_add {
            out.push(s.hit);
        }
        out.extend(self.status_cells.iter().map(|s| s.hit));
        // After the tree and **before** the terminal, because that is the order
        // `hit_test` checks them in and the doc comment above promises it.
        out.extend(self.context_rows.iter().map(|s| s.hit));
        // The menu bar's drop-down rows, in the same place and for the same reason.
        out.extend(self.menu_rows.iter().map(|s| s.hit));
        // After the menu and **before** the terminal, for the same reason: this is the
        // order `hit_test` checks them in and the doc comment above promises it.
        // The panel's **controls**: its buttons and the two arrows of every select
        // row, in the order they were pushed.
        out.extend(self.modal_buttons.iter().map(|s| s.hit));
        // The **Settings page**'s targets, beside the Home button and for the same
        // reason: they are drawn over the terminal band, and a list that left them
        // out would let a walk over "every target" skip a whole page.
        out.extend(self.settings_hits.iter().map(|s| s.hit));
        // The **Files page**'s targets, beside the Settings page's and for the
        // same reason: they are drawn over the terminal band, and a list that
        // left them out would let a walk over "every target" skip a whole
        // page.
        out.extend(self.files_hits.iter().map(|s| s.hit));
        // The **Help page**'s targets, beside the other pages' and for the
        // same reason: a walk over "every target" that left them out would
        // skip a whole page.
        out.extend(self.help_hits.iter().map(|s| s.hit));
        // The **Diagnostics page**'s targets, beside the other pages' and
        // for the same reason: a walk over "every target" that left them
        // out would skip a whole page.
        out.extend(self.diagnostics_hits.iter().map(|s| s.hit));
        // The **Commands page**'s targets, beside the four pages' own.
        out.extend(self.commands_hits.iter().map(|s| s.hit));
        // The **Hosts page**'s targets, beside the other pages' own: a walk
        // over "every target" that left them out would skip a whole page.
        out.extend(self.hosts_hits.iter().map(|s| s.hit));
        // The **Keybindings page**'s targets, beside the other pages' own.
        out.extend(self.keybindings_hits.iter().map(|s| s.hit));
        // The **notices**, beside the pages' own.
        out.extend(self.notices_hits.iter().map(|s| s.hit));
        // The **form page**'s targets, beside the other pages' own: a walk
        // over "every target" that left them out would skip a whole page.
        out.extend(self.form_hits.iter().map(|s| s.hit));
        // The **page's close control**, beside the pages' own: a walk over
        // "every target" that left it out would skip the one control that
        // leaves the page.
        if let Some(spot) = &self.page_close {
            out.push(spot.hit);
        }
        out.push(self.terminal.hit);
        out
    }
}

pub(super) fn contains(band: &Band, x: f32, y: f32) -> bool {
    band.contains((x, y))
}

/// Whether two bands share any pixel.
///
/// Half-open on both axes, like [`Band::contains`]: two bands that only touch
/// along an edge do not overlap, because a click on the seam belongs to neither
/// of them rather than to both.
pub(super) fn overlaps(a: &Band, b: &Band) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

/// Computes where everything clickable is.
///
/// Bands that are empty are **absent from the map**, not present with a zero
/// rectangle: a zero-width band at `x = 0` would swallow every click at the left
/// edge if the containment test were written with `<=` instead of `<`.
pub fn hit_map(
    font: &fontdue::Font,
    l: &Layout,
    cfg: &ChromeConfig,
    state: &ChromeState<'_>,
    tree_scroll: f32,
) -> HitMap {
    let m = Measurer::new(font, cfg.font_px);
    let mut map = HitMap::blank(tree_scroll, l.terminal);

    hit_menu_bar(&mut map, &m, l, state);

    hit_toolbar(&mut map, &m, l, cfg, state);

    hit_side_tabs(&mut map, l, cfg);
    hit_dividers(&mut map, state);

    hit_session_tree(&mut map, &m, l, cfg, state);

    hit_sftp(&mut map, &m, l, cfg, state);

    hit_tiles_or_tabs(&mut map, &m, l, cfg, state);

    hit_home(&mut map, &m, l, cfg, state);

    hit_pages(&mut map, &m, l, cfg, state);

    hit_sidebar_empty(&mut map, &m, l, cfg, state);

    hit_tunnels(&mut map, &m, l, cfg, state);

    hit_macros(&mut map, &m, l, cfg, state);

    hit_menu_dropdown(&mut map, &m, l, cfg, state);

    hit_context_menu(&mut map, &m, l, cfg, state);

    hit_scrollbar(&mut map, &m, l, cfg, state);
    hit_search(&mut map, &m, l, cfg, state);

    hit_modal(&mut map, &m, l, cfg, state);

    hit_status(&mut map, &m, l, cfg, state);

    map
}

/// The menu bar's items.
fn hit_menu_bar(map: &mut HitMap, m: &Measurer<'_>, l: &Layout, state: &ChromeState<'_>) {
    // --- the menu bar ------------------------------------------------------
    let mut x = MENU_PAD;
    for (i, item) in state.menu.iter().enumerate() {
        x += MENU_PAD;
        let w = m.width(item);
        if x + w > l.menu_bar.w {
            break;
        }
        map.menu.push(Spot {
            hit: Hit::MenuItem(i),
            band: Band {
                x: x - MENU_PAD * 0.5,
                y: l.menu_bar.y,
                // Half a padding either side: the gap between two items is as clickable
                // as the item, and a 2 px target is not a target.
                w: w + MENU_PAD,
                h: l.menu_bar.h,
            },
        });
        x += w;
    }
}

/// The toolbar's buttons, left and right.
fn hit_toolbar(
    map: &mut HitMap,
    m: &Measurer<'_>,
    l: &Layout,
    cfg: &ChromeConfig,
    state: &ChromeState<'_>,
) {
    // --- the toolbar -------------------------------------------------------
    // The button's width comes from [`toolbar_spot_width`], which measures the **label**
    // at `ui.toolbar_label_px` and the icon at `ui.toolbar_icon_px` — the two numbers the
    // painter draws with. It used to be the `TOOL_ICON` constant, which is how a button
    // could be 34 px wide here and carry a 26 px mark there without either noticing: the
    // map and the painter were each right about their own number.
    let spot_w = |label: &str| toolbar_spot_width(label, cfg, m);
    let right_count = TOOLBAR_RIGHT.len();
    let left = state
        .toolbar
        .len()
        .saturating_sub(right_count)
        .min(state.toolbar.len());
    let pad = 8.0f32;
    let mut tx = pad;
    // A toolbar too narrow for every button gives up *Close all* first: it is in
    // the Terminal menu and on every tab, and Settings and Help keep their place.
    let all: f32 = state
        .toolbar
        .iter()
        .take(left)
        .map(|item| spot_w(&item.label))
        .sum();
    let narrow = pad + all - TOOL_GAP > l.toolbar.w;
    for (i, item) in state.toolbar.iter().take(left).enumerate() {
        if narrow && crate::chrome::toolbar_key(i) == Some("toolbar.close-all-tabs") {
            continue;
        }
        let w = spot_w(&item.label);
        if tx + (w - TOOL_GAP) > l.toolbar.w {
            break;
        }
        map.toolbar.push(Spot {
            hit: Hit::ToolbarButton(i),
            band: Band {
                x: tx - TOOL_GAP * 0.5,
                y: l.toolbar.y,
                w,
                h: l.toolbar.h,
            },
        });
        tx += w;
    }
    let mut rx = l.toolbar.x + l.toolbar.w - pad;
    for (n, item) in state
        .toolbar
        .iter()
        .rev()
        .take(right_count.min(state.toolbar.len()))
        .enumerate()
    {
        let w = spot_w(&item.label);
        rx -= w - TOOL_GAP;
        // The index is into `state.toolbar`, so it counts **from the end**: the
        // first one drawn on the right is the last element.
        let index = state.toolbar.len() - 1 - n;
        map.toolbar.push(Spot {
            hit: Hit::ToolbarButton(index),
            band: Band {
                x: rx - TOOL_GAP * 0.5,
                y: l.toolbar.y,
                w,
                h: l.toolbar.h,
            },
        });
        rx -= TOOL_GAP;
    }
}

/// The side tabs and the splitter.
fn hit_side_tabs(map: &mut HitMap, l: &Layout, cfg: &ChromeConfig) {
    // --- the side tabs and the splitter --------------------------
    //
    // A slot that does not fit entirely is **not** a target, for the reason the tree rows give: a
    // target for something that is not drawn is a click that does nothing, and the strip's bottom
    // in a short window is exactly that.
    //
    // ## The `y` is `index * slot`, and it has to be
    //
    // This loop built every band at `l.side_tabs.y` — the four `Spot`s were the **same
    // rectangle** four times, so the painter drew four icons into one 28×28 px square and
    // the window showed the last of them. Nothing caught it: the map is what the click
    // handler uses, so every pixel of the strip answered `SideTab(Sessions)` and answered
    // it correctly; `side_tab_empty_state` is a pure function; and `ci/gui-demo.sh`
    // reported 7625 non-background pixels. The **Windows capture** is what showed one
    // star where four tabs should be.
    // `tests/layout_shell.rs::every_side_tab_draws_its_icon_in_its_own_slot_inside_the_\
    // strip` is what holds it there, and it asserts the slots are on four **distinct**
    // rows as well as one icon each.
    let slot = l.side_tabs.w;
    for (i, t) in SIDE_TABS.iter().enumerate() {
        let band = Band::at(l.side_tabs.x, l.side_tabs.y + i as f32 * slot, slot, slot);
        if band.is_empty() || band.y + band.h > l.side_tabs.y + l.side_tabs.h + 0.5 {
            break;
        }
        map.side_tabs.push(Spot {
            hit: Hit::SideTab(*t),
            band,
        });
    }
    // The splitter is a target only where there is a sidebar to drag, which is what
    // `!l.sidebar.is_empty()` says — and the band itself already carries the width.
    if !l.sidebar.is_empty() && !l.splitter.is_empty() {
        map.splitter = Some(Spot {
            hit: Hit::Splitter,
            band: l.splitter,
        });
    } else {
        // A collapsed sidebar's **handle**: a click on it brings the sidebar
        // back (Files redesign, part 8).
        let handle = super::layout::sidebar_handle(l, cfg);
        if !handle.is_empty() {
            map.splitter = Some(Spot {
                hit: Hit::Splitter,
                band: handle,
            });
        }
    }
}

/// The pane dividers.
fn hit_dividers(map: &mut HitMap, state: &ChromeState<'_>) {
    // --- the pane dividers ----------------------------------------
    //
    // From the **state**, not from the layout: which cuts exist is a fact about the
    // window's sessions, and `layout` is a pure function of the size and the config so
    // that both the painter and the size code cannot disagree about where the chrome
    // is. A cut is state in the same way a scroll offset is state, and it travels the
    // same road into the map.
    //
    // The hit names the divider by its **index in this list**, and not by the pane
    // that owns the cut: a tree's two cuts can share an owner (the left spine of
    // `Split(Split(a, b), c)` has two cuts whose first halves are the same pane),
    // and two targets that carry the same value are one target to a person.
    for (index, d) in state.dividers.iter().enumerate() {
        if !d.band.is_empty() {
            map.dividers.push(Spot {
                hit: Hit::PaneDivider(index),
                band: d.band,
            });
        }
    }
}

/// The session tree.
fn hit_session_tree(
    map: &mut HitMap,
    m: &Measurer<'_>,
    l: &Layout,
    cfg: &ChromeConfig,
    state: &ChromeState<'_>,
) {
    // --- the session tree --------------------------------------------------
    //
    // **A closed column holds no targets** (`sidebar_open`, the rule the
    // splitter two sections above already keeps): the sidebar's width is zero
    // when the person collapses it, when `ui.sidebar_auto_collapse` closes it
    // below the design's working width, and when the window is too narrow for
    // it. A row of a column that is not drawn used to go into the map with `w =
    // 0.0` — and a target with no width is a target no pointer can meet: a
    // driver that centres a click on it computes `x + 0/2` and presses the
    // side-tab strip. `hit_map`'s own rule is that an empty band is **absent**
    // from the map, not present with a zero rectangle. The rail's **side tab**
    // stays a target, which is the way back in: a driver that wants the rows
    // clicks the tab and reads the rows from the next frame.
    let sidebar_open = !l.sidebar.is_empty();
    //
    // The tree's targets exist **only on the Sessions tab**, which is the painter's own
    // rule: `paint_sidebar` draws a pane, a panel or an empty state and returns for every
    // other tab, and reaches the rows only when `side_tab` is `Sessions`. An ungated map
    // gives a pane's control a phantom row above it — with the SFTP tab open, the left
    // edge of *Up* is inside row 0's twisty band, and the smallest-area rule hands the
    // click to a row nobody can see. The rows, dots and badges were already ungated before
    // F1; the twisty adds a small band on every folder row, which is what made the
    // phantom win.
    if sidebar_open && state.side_tab == SideTab::Sessions {
        let row_h = cfg.tree_row_height;
        // The **filter box**: the band's first row, and the tree's rows move
        // down by one row so the filter is not drawn over them. The band is
        // the **same** one the painter draws — the filter's own row — so a
        // click in the filter cannot reach the tree under it.
        if state.transfer_line.is_some() {
            map.sidebar_transfers = Some(Spot {
                hit: Hit::SidebarTransfers,
                band: sidebar_transfer_band(l, cfg),
            });
        }
        let filter_shown = sidebar_filter_shown(state);
        if filter_shown {
            map.sidebar_filter = Some(Spot {
                hit: Hit::SidebarFilter,
                band: sidebar_filter_row(l, cfg),
            });
        }
        let tree_area = sidebar_tree_area(l, cfg, filter_shown, state.transfer_line.is_some());
        // **Every** row, walked, because a scrolled tree's visible rows are not its
        // first ones: stopping after N rows would put the scrollbar's thumb against the
        // last row *on screen* while it represents the last row *in the tree*.
        //
        // A row is included only if it **fits entirely**. That is exact rather than
        // approximate because [`TerminalApp::clamp_scroll`] rounds the offset to whole
        // rows, so the two can never disagree — and a partially visible row would put its
        // label and its click target across the sidebar's bottom edge, into the terminal.
        for (i, _row) in state.tree.iter().enumerate() {
            // The **pitch** steps the rows, the **height** stays the row's own:
            // in `comfortable` the four pixels between the bands are the row
            // list's gap, and in the other densities the pitch is the height and
            // the walk is exactly what it was.
            let y = tree_area.y + i as f32 * cfg.tree_row_pitch - map.tree_scroll;
            // Entirely above the sidebar: keep walking, there may be more below.
            if y + row_h <= tree_area.y {
                continue;
            }
            // Not entirely below: stop, because this one is partly off the edge.
            if y + row_h > tree_area.y + tree_area.h {
                break;
            }
            map.tree_rows.push(Spot {
                hit: Hit::TreeRow(i),
                // The whole row, not just the label: a tree row is a target the size of
                // the sidebar, and clicking to the right of a 12-character name must
                // still open it.
                band: Band {
                    x: l.sidebar.x,
                    y,
                    w: l.sidebar.w,
                    h: row_h,
                },
            });
            // The **live dot**, as its own target. The band comes from the same
            // function the painter draws it with, so the dot that is drawn and the
            // dot that is pressed are the same dot.
            if let Some(band) = tree_dot_band(m, l, cfg, _row, y, row_h) {
                map.tree_dots.push(Spot {
                    hit: Hit::TreeDot(i),
                    band,
                });
            }
            // The **twisty** of a folder. Its band is [`tree_marks`]'s, the function
            // the painter draws the triangle with — so the triangle that is drawn and
            // the triangle that is clicked are the same triangle. The hit is the row's,
            // because that is what the triangle does: it toggles the folder.
            if matches!(_row.kind, RowKind::Folder { .. }) {
                map.tree_twisties.push(Spot {
                    hit: Hit::TreeRow(i),
                    band: tree_marks(m, cfg, l, _row, y, row_h).twisty,
                });
            }
            // The **badges**, each its own target: a badge is smaller than the row it
            // sits in, and the smallest-area rule is what tells them apart.
            for (j, band) in tree_badge_bands(m, l, cfg, _row, y, row_h)
                .into_iter()
                .enumerate()
            {
                map.tree_badges.push(Spot {
                    hit: Hit::TreeBadge(i, j),
                    band,
                });
            }
            for (j, band) in tree_tag_bands(m, l, cfg, _row, y, row_h)
                .into_iter()
                .take(_row.tags.len().min(2))
                .enumerate()
            {
                map.tree_tags.push(Spot {
                    hit: Hit::TreeTag(i, j),
                    band,
                });
            }
        }
        // The **scrollbar**, only when there is something to scroll. The rows end
        // where it starts: a press on the bar must never reach the row beside it.
        let total = state.tree.len();
        if total > map.tree_rows.len() {
            let w = cfg.scrollbar_width;
            let track = Band::at(l.sidebar.x + l.sidebar.w - w, tree_area.y, w, tree_area.h);
            let thumb = (track.h * map.tree_rows.len() as f32 / total as f32).max(8.0);
            // The thumb's **position** follows the scroll, and its height is the
            // fraction of the tree that fits. The extent is the **pitch**'s — the last
            // row's bottom is at `(total - 1) * pitch + row`, and the comfortable
            // density's gap is the distance between bands, not more tree.
            let max_scroll = max_tree_scroll(total, cfg.tree_row_pitch, row_h, tree_area.h);
            let offset = if max_scroll > 0.0 {
                (track.h - thumb).max(0.0) * (map.tree_scroll / max_scroll).clamp(0.0, 1.0)
            } else {
                0.0
            };
            for row in &mut map.tree_rows {
                row.band.w = (row.band.w - w).max(0.0);
            }
            map.tree_thumb = Some(Band::at(track.x, track.y + offset, w, thumb));
            map.tree_scrollbar = Some(Spot {
                hit: Hit::TreeScrollbar,
                band: track,
            });
        }
    }
}

/// The SFTP pane's rows.
fn hit_sftp(
    map: &mut HitMap,
    m: &Measurer<'_>,
    l: &Layout,
    cfg: &ChromeConfig,
    state: &ChromeState<'_>,
) {
    let sidebar_open = !l.sidebar.is_empty();
    // --- the SFTP pane's rows ----------------------------
    //
    // The **visible** rows of the pane, and their bands are the rows the
    // painter draws them in: the same arithmetic, one place, so that the row
    // that is drawn and the row that is clicked are the same row.
    if let Some(view) = state.sftp {
        // The pane is **on screen** only while its side tab is the open one.
        // The view outlives a tab switch (the pane keeps its folder), and a map
        // that kept its targets would make the tree's empty space the browser's
        // until the next listing.
        if sidebar_open && state.side_tab == SideTab::Sftp {
            // The **whole sidebar** is the browser's empty space; the rows below
            // are smaller targets inside it, and the smallest-area rule answers a
            // row before it. The band is what makes a click on the path, the note
            // or the space under the last entry belong to the browser.
            map.sftp_empty = Some(Spot {
                hit: Hit::SftpEmpty,
                band: l.sidebar,
            });
            // The **first row** is where the layout puts it — under the path and
            // the note — and not at the top of the sidebar. The painter draws the
            // path and the note there, so a map that started its rows at
            // `sidebar.y` made the first two rows cover the two lines that say
            // where the pane is. The same `sftp_pane_layout` the painter uses is
            // the one geometry, so the row that is drawn and the row that is
            // clicked are the same row.
            let place = sftp_pane_layout_for(l, cfg, m, SftpRows::of(view));
            // The **path** is a field: its own target, inside the browser's
            // empty space, so a click on the address gives it the caret and a
            // click beside it gives the pane the keyboard.
            if !place.path.is_empty() {
                map.sftp_path = Some(Spot {
                    hit: Hit::SftpPath,
                    band: place.path,
                });
            }
            // The **toolbar**: the bands are the layout's own, so a button
            // drawn at one place is clicked there. A zero-width slot (a
            // sidebar narrower than its padding) is not a target, for the
            // reason a row that does not fit is not one.
            for (tool, band) in SFTP_TOOLS.iter().zip(place.tools) {
                if band.is_empty() {
                    continue;
                }
                map.sftp_tools.push(Spot {
                    hit: Hit::SftpTool(*tool),
                    band,
                });
            }
            if !place.more.is_empty() {
                map.sftp_tools.push(Spot {
                    hit: Hit::SftpTool(SftpTool::More),
                    band: place.more,
                });
            }
            // The arrow of the path box, then the column headings and the
            // separators between them: bands from the one layout.
            let field = sftp_path_field(place.path, cfg);
            if !field.is_empty() {
                map.sftp_extras.push(Spot {
                    hit: Hit::SftpPathArrow,
                    band: path_box_arrow(field, cfg),
                });
            }
            for (i, band) in sftp_column_bands(m, cfg, place.header, &view.columns)
                .into_iter()
                .enumerate()
            {
                if band.w < 1.0 {
                    continue;
                }
                map.sftp_extras.push(Spot {
                    hit: Hit::SftpHeader(i),
                    band,
                });
                let edge = (4.0 * cfg.scale).max(3.0);
                map.sftp_extras.push(Spot {
                    hit: Hit::SftpColumnEdge(i),
                    band: Band::at(band.x + band.w - edge * 0.5, band.y, edge, band.h),
                });
            }
            // The failed listing's **block** and the slow listing's **Cancel**:
            // buttons drawn from the same layout, so a button is pressed where
            // it is drawn.
            if let Some(block) = &view.state {
                let laid = state_block_layout(m, cfg, place.state, block, view.details_open);
                map.sftp_state_buttons.extend(state_block_hits(
                    &laid,
                    crate::file_state::StateSurface::Sidebar,
                ));
            }
            if view.load.is_slow() {
                map.sftp_state_buttons.push(Spot {
                    hit: Hit::StateButton(
                        crate::file_state::StateSurface::Sidebar,
                        crate::file_state::StateButton::Cancel,
                    ),
                    band: cancel_band(m, cfg, place.note),
                });
            }
            map.sftp_extras.extend(super::sidebar_queue::panel_hits(
                m,
                cfg,
                &place.panel,
                &view.queue,
            ));
            for (i, _row) in view.rows.iter().take(place.rows).enumerate() {
                let y = place.first_row.y + i as f32 * cfg.tree_row_pitch;
                if y + cfg.tree_row_height > l.sidebar.y + l.sidebar.h {
                    break;
                }
                map.sftp_rows.push(Spot {
                    hit: Hit::SftpRow(i),
                    band: Band {
                        x: l.sidebar.x,
                        y,
                        w: l.sidebar.w,
                        h: cfg.tree_row_height,
                    },
                });
            }
        }
    }
}

/// The tiles, or the tabs.
fn hit_tiles_or_tabs(
    map: &mut HitMap,
    m: &Measurer<'_>,
    l: &Layout,
    cfg: &ChromeConfig,
    state: &ChromeState<'_>,
) {
    // --- the tiles, or the tabs --------------------------------
    if let Some(view) = state.tiles {
        let cells = crate::tile_view::tile_cells(l.terminal, view.layout, &view.indices());
        for cell in &cells {
            map.tiles.push(Spot {
                hit: Hit::TileBody(cell.tab),
                band: cell.band,
            });
            let title = view
                .tabs
                .iter()
                .find(|tile| tile.tab == cell.tab)
                .map_or("", |tile| tile.title.as_str());
            map.tile_checks.push(Spot {
                hit: Hit::TileCheck(cell.tab),
                band: crate::tile_view::check_band(cell.footer, m, title),
            });
            map.tile_closes.push(Spot {
                hit: Hit::TileClose(cell.tab),
                band: cell.close,
            });
        }
        // The bar: *Exit* at the right-hand end, and the page arrows when there
        // is more than one page. The arrows sit at the band's own ends, the way
        // the tab strip's do, and the right one is just inside *Exit*.
        let bar = l.tab_bar;
        if !bar.is_empty() {
            let exit_w = (m.width(&emuterra_session::tr!("tile-view.exit"))
                + crate::tile_view::TILE_BAR_PAD * 2.0)
                .max(crate::tile_view::EXIT_MIN_W)
                .min(bar.w);
            let exit = Band::at(bar.x + bar.w - exit_w, bar.y, exit_w, bar.h);
            map.tile_exit = Some(Spot {
                hit: Hit::TileExit,
                band: exit,
            });
            if view.pages > 1 {
                map.tile_page_left = Some(Spot {
                    hit: Hit::TilePageLeft,
                    band: Band::at(bar.x, bar.y, crate::tile_view::TILE_ARROW_W, bar.h),
                });
                map.tile_page_right = Some(Spot {
                    hit: Hit::TilePageRight,
                    band: Band::at(
                        (exit.x - crate::tile_view::TILE_BAR_PAD - crate::tile_view::TILE_ARROW_W)
                            .max(bar.x + crate::tile_view::TILE_ARROW_W),
                        bar.y,
                        crate::tile_view::TILE_ARROW_W,
                        bar.h,
                    ),
                });
            }
        }
    } else {
        // --- the tabs --------------------------------
        //
        // The widths, the scroll window and the arrows are **one function**
        // ([`tab_strip`]), because the strip used to compute them inline and `break`
        // at the first tab that did not fit — so every tab past the edge was
        // unreachable. The painter reads the same plan's bands, so a tab is drawn
        // where it is clicked.
        let plan = tab_strip_with_shell_choice(
            l,
            cfg,
            m,
            state.tabs,
            state.tab_scroll,
            ShellChoiceState {
                labels: state.shell_choice_labels,
                open: state.shell_choice_open,
            },
        );
        map.tabs = plan.tabs;
        map.tab_closes = plan.closes;
        map.tab_scroll_left = plan.left_arrow;
        map.tab_scroll_right = plan.right_arrow;
        map.new_tab = plan.new_tab;
        map.shell_choice = plan.shell_choice;
        map.shell_options = plan.shell_options;
        map.tab_scroll = plan.scroll;
        map.tab_scroll_max = plan.max_scroll;
    }
}

/// The Home tab's content.
fn hit_home(
    map: &mut HitMap,
    m: &Measurer<'_>,
    l: &Layout,
    cfg: &ChromeConfig,
    state: &ChromeState<'_>,
) {
    // --- the Home tab's content ------------------------------------
    //
    // Only when Home is what is being shown, and from the **same** `home_layout` the
    // painter calls: the button is over the terminal band, so a stale or second
    // computation would make a click land on the grid instead of on the button.
    if let Some(home) = state.home {
        let texts = home_texts(&home);
        let hl = home_layout(l.terminal, cfg, m, &texts);
        map.home_start = Some(Spot {
            hit: Hit::HomeStart,
            band: hl.button,
        });
        map.home_quick_connect = Some(Spot {
            hit: Hit::HomeQuickConnect,
            band: hl.quick,
        });
        map.home_show_hosts = hl.show_hosts.map(|band| Spot {
            hit: Hit::HomeShowHosts,
            band,
        });
        map.home_new_session = Some(Spot {
            hit: Hit::HomeNewSession,
            band: hl.new_session,
        });
        map.home_recent = hl
            .recent_connect
            .iter()
            .enumerate()
            .map(|(i, band)| Spot {
                hit: Hit::HomeRecent(i),
                band: *band,
            })
            .collect();
        map.home_recent_clear = if home.recent_enabled && !home.recent_connections.is_empty() {
            hl.recent_clear.map(|band| Spot {
                hit: Hit::HomeRecentClear,
                band,
            })
        } else {
            None
        };
        // The **first-run steps**, and the line that dismisses them — from the
        // **same** `home_layout` the painter calls, for the reason the start
        // button above is built there.
        //
        // The **compact** guide draws the **next action** — the pending step — and
        // it is not always the first one, so the band and the step's own number
        // are two things: the layout says which step each drawn row stands for.
        for (row, step) in hl.step_indices.iter().copied().enumerate() {
            if !texts.step_pending.get(step).copied().unwrap_or(false) {
                continue;
            }
            let Some(action) = hl.step_actions.get(row).copied() else {
                continue;
            };
            map.home_steps.push(Spot {
                hit: Hit::HomeStep(step),
                band: action,
            });
            map.home_step_skip.push(Spot {
                hit: Hit::HomeStepSkip(step),
                band: hl.step_skip[row],
            });
        }
        map.home_skip = hl.do_not_show.map(|band| Spot {
            hit: Hit::HomeSkip,
            band,
        });
    }
}

/// Every page's targets and the page close control.
fn hit_pages(
    map: &mut HitMap,
    m: &Measurer<'_>,
    l: &Layout,
    cfg: &ChromeConfig,
    state: &ChromeState<'_>,
) {
    // --- the Settings page ---------------------------------
    //
    // Every target of the page, from the **one** layout the painter draws: the
    // category tabs, the rows, their controls and Resets, the search field, the
    // hits' list, the scrollbar and the three foot buttons. A page that is not
    // showing has no layout here and therefore no target, so a control that is not
    // drawn cannot be clicked.
    if let Some(view) = state.settings_page.as_ref() {
        map.settings_hits = settings_page_hits(view);
    }
    // The **Files page**'s targets, built from the same layout the painter
    // draws.
    if let Some(view) = state.files_page.as_ref() {
        map.files_hits = files_page_hits(view, cfg);
    }
    // The **Help page**'s targets, built from the same layout the painter
    // draws.
    if let Some(view) = state.help_page.as_ref() {
        map.help_hits = help_page_hits(m, cfg, view);
    }
    // The **Diagnostics page**'s targets, built from the same layout the
    // painter draws.
    if let Some(view) = state.diagnostics_page.as_ref() {
        map.diagnostics_hits = diagnostics_page_hits(view);
    }
    // The **Commands page**'s targets, built from the same layout the painter
    // draws.
    if let Some(view) = state.commands_page.as_ref() {
        map.commands_hits = commands_page_hits(view);
    }
    // The **Hosts page**'s targets, built from the same layout the painter
    // draws.
    if let Some(view) = state.hosts_page.as_ref() {
        map.hosts_hits = hosts_page_hits(view);
    }
    // The **Keybindings page**'s targets, built from the same layout the
    // painter draws.
    if let Some(view) = state.keybindings_page.as_ref() {
        map.keybindings_hits = keybindings_page_hits(view);
    }
    // The **notices**, built from the **same** bands the painter draws — so
    // the notice that is drawn and the notice that is clicked are the same
    // one.
    map.notices_hits = notice_hits(m, cfg, l, state.notices);
    // The **form page**'s targets: the rows, the buttons and the controls
    // inside a row — from the **same** bands the painter draws them with, so
    // a button that is drawn in one place and pressed in another cannot
    // happen.
    if let Some(view) = state.form_page.as_ref() {
        map.form_hits = form_page_hits(view, cfg, m);
    }
    // The **page's close control**: the `✕` in the header of the page that is
    // showing, from the **same** layout the painter draws.
    //
    // **One** target for every page — only one page shows at a time. The
    // Settings page has none: its foot has *Cancel* and its tab has a cross.
    map.page_close = [
        state.files_page.as_ref().map(|view| view.layout.close),
        state.help_page.as_ref().map(|view| view.layout.close),
        state
            .diagnostics_page
            .as_ref()
            .map(|view| view.layout.close),
        state.commands_page.as_ref().map(|view| view.layout.close),
        // The **form page**: the same close control, in the **form page's**
        // own header.
        state.form_page.as_ref().map(|view| view.layout.close),
    ]
    .into_iter()
    .flatten()
    .next()
    .map(|band| Spot {
        hit: Hit::PageClose,
        band,
    });
}

/// The sidebar's empty state.
fn hit_sidebar_empty(
    map: &mut HitMap,
    m: &Measurer<'_>,
    l: &Layout,
    cfg: &ChromeConfig,
    state: &ChromeState<'_>,
) {
    let sidebar_open = !l.sidebar.is_empty();
    // --- the sidebar's empty state --------------------------
    //
    // The **action** only: the sentence above it is not a control, and a target
    // for something that is not drawn is a click that does nothing.
    //
    // The **Tools** tab's action is a target of its own: the sidebar's own action
    // opens the import checklist, and a window whose *Tools* tab is empty must
    // not answer *Add a tunnel…* with the hosts of the SSH config.
    let tunnel_rows = state.tunnels.map_or(0, TunnelPanel::len);
    // A running recording keeps the panel (with its *Stop*) even with no macro yet.
    let macro_rows = state.macros.map_or(0, |view| {
        if view.recording {
            view.rows.len().max(1)
        } else {
            view.rows.len()
        }
    });
    if let Some(empty) =
        sidebar_empty_state_for(state, tunnel_rows, macro_rows).filter(|_| sidebar_open)
    {
        // The empty state lives in the **tree area** — below the filter's row
        // — so the sentence is never drawn under the filter.
        let empty_area = sidebar_tree_area(
            l,
            cfg,
            sidebar_filter_shown(state),
            state.transfer_line.is_some(),
        );
        if empty.action.is_some() {
            let el = if state.side_tab == SideTab::Tools {
                compact_empty_state_layout(empty_area, m, &empty)
            } else {
                empty_state_layout(empty_area, m, &empty)
            };
            if let Some(band) = el.action {
                if state.side_tab == SideTab::Tools {
                    map.tunnel_add = Some(Spot {
                        hit: Hit::TunnelAdd,
                        band,
                    });
                } else if state.side_tab == SideTab::Macros {
                    // The **Macros** tab's action is a target of its own, for
                    // the reason the *Tools* tab's is: the sidebar's own
                    // action opens the import checklist.
                    map.macro_add = Some(Spot {
                        hit: Hit::MacroAction(MacroAction::Record),
                        band,
                    });
                } else if state.side_tab == SideTab::Sftp {
                    // The **SFTP** tab has no remote side, and its action is
                    // *New session…*: the sidebar's own action opens the
                    // import checklist, and a person with no remote session
                    // wants a host, not their ssh config's aliases.
                    map.sidebar_empty_new = Some(Spot {
                        hit: Hit::SidebarEmptyNew,
                        band,
                    });
                } else {
                    map.sidebar_empty = Some(Spot {
                        hit: Hit::SidebarEmpty,
                        band,
                    });
                }
            }
        }
        if empty.action2.is_some() {
            let el = if state.side_tab == SideTab::Tools {
                compact_empty_state_layout(empty_area, m, &empty)
            } else {
                empty_state_layout(empty_area, m, &empty)
            };
            if let Some(band) = el.action2 {
                map.sidebar_empty_new = Some(Spot {
                    hit: Hit::SidebarEmptyNew,
                    band,
                });
            }
        }
    }
}

/// The tunnels panel.
fn hit_tunnels(
    map: &mut HitMap,
    m: &Measurer<'_>,
    l: &Layout,
    cfg: &ChromeConfig,
    state: &ChromeState<'_>,
) {
    let sidebar_open = !l.sidebar.is_empty();
    // --- the tunnels panel -----------------------------------
    //
    // The rows are built **once**, here, and both the painter and the click
    // handler read them — the same rule the tree's rows and the SFTP pane's
    // rows keep. A row that is drawn in one place and clicked in another is a
    // control that cannot be pressed.
    if sidebar_open && state.side_tab == SideTab::Tools {
        if let Some(panel) = state.tunnels {
            let ordered = panel.ordered();
            let row_h = cfg.tree_row_height;
            // *Add a tunnel…* follows the rows, and stays at the sidebar's
            // foot when they are more than it holds. An empty panel has its
            // own, in the empty state.
            let mut rows_end = l.sidebar.y + l.sidebar.h;
            if !ordered.is_empty() {
                let pad = cfg.spacing_unit.max(1.0);
                let button_h = crate::look::FormTokens::from(cfg).button_h;
                let width = (l.sidebar.w - cfg.scrollbar_width - 2.0 * pad).max(0.0);
                let shown = ordered.len().saturating_sub(panel.scroll());
                let y = (l.sidebar.y + row_h * shown as f32 + pad).min(rows_end - button_h);
                map.tunnel_add = Some(Spot {
                    hit: Hit::TunnelAdd,
                    band: Band::at(l.sidebar.x + pad, y, width, button_h),
                });
                rows_end = y;
            }
            for (i, mut row) in tunnel_panel_layout(l.sidebar, cfg, m, &ordered)
                .into_iter()
                .enumerate()
            {
                let Some(view) = ordered.get(i) else {
                    continue;
                };
                // The wheel's scroll: rows above it are gone, the rest move up,
                // and a row that would pass the sidebar's foot is not shown.
                let Some(slot) = i.checked_sub(panel.scroll()) else {
                    continue;
                };
                let shift = row_h * panel.scroll() as f32;
                for band in [&mut row.text, &mut row.sparkline, &mut row.action] {
                    band.y -= shift;
                }
                if row.text.y + row_h > rows_end {
                    let _ = slot;
                    continue;
                }
                map.tunnel_rows.push(TunnelRowSpot {
                    text: Spot {
                        hit: Hit::TunnelRow(i),
                        band: row.text,
                    },
                    action: Spot {
                        hit: Hit::TunnelAction(i, row.action_kind),
                        band: row.action,
                    },
                    sparkline: row.sparkline,
                    view: (*view).clone(),
                    traffic: panel.traffic(view.id).to_vec(),
                });
            }
        }
    }
}

/// The macros panel.
fn hit_macros(
    map: &mut HitMap,
    m: &Measurer<'_>,
    l: &Layout,
    cfg: &ChromeConfig,
    state: &ChromeState<'_>,
) {
    let sidebar_open = !l.sidebar.is_empty();
    // --- the macros panel -----------------------------------
    //
    // The rows and the four actions are built **once**, here, and both the
    // painter and the click handler read them — the same rule the tree's rows
    // and the tunnels panel's rows keep.
    if sidebar_open && state.side_tab == SideTab::Macros {
        if let Some(view) = state.macros {
            let layout = macro_panel_layout(l.sidebar, cfg, m, view);
            for (action, band) in layout.actions {
                map.macro_actions.push(Spot {
                    hit: Hit::MacroAction(action),
                    band,
                });
            }
            for (i, band) in layout.rows.into_iter().enumerate() {
                if band.is_empty() || band.y + band.h > l.sidebar.y + l.sidebar.h {
                    continue;
                }
                map.macro_rows.push(Spot {
                    hit: Hit::MacroRow(i),
                    band,
                });
            }
        }
    }
}

/// The menu bar's drop-down.
fn hit_menu_dropdown(
    map: &mut HitMap,
    m: &Measurer<'_>,
    l: &Layout,
    cfg: &ChromeConfig,
    state: &ChromeState<'_>,
) {
    // --- the menu bar's drop-down --------------------------
    //
    // The **same** `menu_layout` the painter calls, and for the same reason the
    // context menu's rows are: one answer to "where is row 2", or a panel that is
    // drawn in one place and clicked in another.
    if let Some(open) = state.menu_bar {
        let rows = bar_rows(open);
        let metrics = crate::context_menu::MenuMetrics::for_chrome(cfg, m);
        let layout =
            crate::context_menu::menu_layout(open.at, &rows, metrics, m, l.window, open.selected);
        for (i, row) in layout.rows.iter().enumerate() {
            map.menu_rows.push(Spot {
                hit: rows[layout.first_item + i].hit,
                band: *row,
            });
        }
    }
}

/// The context menu.
fn hit_context_menu(
    map: &mut HitMap,
    m: &Measurer<'_>,
    l: &Layout,
    cfg: &ChromeConfig,
    state: &ChromeState<'_>,
) {
    // --- the context menu -----------------------------------------
    //
    // **After** everything else, and from the same `menu_layout` the painter calls. A
    // candidate list in `hit_test` is checked smallest-area-first, so adding these last is
    // enough for them to win against anything they overlap — which is what a floating menu
    // has to do, or a click on "Paste" would fall through to the terminal underneath.
    if let Some(open) = state.context {
        let rows = context_menu_rows(open);
        let metrics = crate::context_menu::MenuMetrics::for_chrome(cfg, m);
        let layout =
            crate::context_menu::menu_layout(open.at, &rows, metrics, m, l.window, open.selected);
        for (i, row) in layout.rows.iter().enumerate() {
            map.context_rows.push(Spot {
                hit: rows[layout.first_item + i].hit,
                band: *row,
            });
        }
        // The **submenu**, when one is open. Beside the main menu and from the
        // same `submenu_layout` the painter calls, for the reason the rows
        // above are: a click on a name has to land on the name that was drawn.
        if let Some(sub) = open.submenu.as_ref() {
            let sub_rows = submenu_rows(sub);
            let sub_layout = crate::context_menu::submenu_layout(
                &layout,
                metrics,
                m,
                l.window,
                &sub_rows,
                sub.selected,
            );
            for (i, row) in sub_layout.rows.iter().enumerate() {
                map.context_rows.push(Spot {
                    hit: sub_rows[sub_layout.first_item + i].hit,
                    band: *row,
                });
            }
        }
    }
}

/// The terminal's scrollbar and its pill.
fn hit_scrollbar(
    map: &mut HitMap,
    m: &Measurer<'_>,
    l: &Layout,
    cfg: &ChromeConfig,
    state: &ChromeState<'_>,
) {
    // --- the terminal's scrollbar and its pill ------------------
    //
    // **After** the context menu, so a menu's rows win: a menu is floating over the whole
    // window and the bar is under it, and `hit_test` takes the smallest matching band
    // anyway.
    //
    // Both bands come from the **same functions** the painter calls —
    // [`scrollbar_track`], [`Scrollbar::thumb`] and [`new_lines_pill`] — because the bar
    // is a **target** and not a decoration: a thumb drawn at one height and dragged to
    // another is the tree scrollbar's defect all over again, and it is invisible in a
    // screenshot.
    let track = scrollbar_track_in(active_pane_band(state, l), cfg);
    if !track.is_empty()
        && state
            .scrollbar
            .thumb(track.h, cfg.tree_row_height)
            .is_some()
    {
        // The band may be wider than the bar, and it grows **inwards**: the window's
        // own edge is on the other side.
        let grab = cfg.scrollbar_grab.max(track.w);
        map.scrollbar = Some(Spot {
            hit: Hit::Scrollbar,
            band: Band::at(track.x + track.w - grab, track.y, grab, track.h),
        });
    }
    // The pill over the **active pane's** corner, as the painter draws it — one
    // rectangle for both, or a button drawn in one place and clickable in another.
    let mut pane_layout = *l;
    pane_layout.terminal = active_pane_band(state, l);
    if let Some(band) = new_lines_pill(&pane_layout, cfg, m, state.scrollbar.unseen) {
        map.new_lines_pill = Some(Spot {
            hit: Hit::JumpToBottom,
            band,
        });
    }
}

/// The search bar's controls.
fn hit_search(
    map: &mut HitMap,
    m: &Measurer<'_>,
    l: &Layout,
    cfg: &ChromeConfig,
    state: &ChromeState<'_>,
) {
    // The search bar's two switches, from the **same** band arithmetic the
    // painter uses: `search_bar` for the plate, `search_inner` for its inside,
    // and the same count width that pushes the switches left. A switch drawn
    // in one place and pressed in another is exactly the defect this map
    // exists to prevent, and it is invisible in a picture.
    if let Some(search) = state.search.as_ref() {
        let count = search_bar_text(search.count, cfg.search_max_rows);
        if let Some(bar) = search_bar(l, cfg, m, search.needle, count.as_deref()) {
            let inner = search_inner(bar);
            if !inner.is_empty() {
                let slots = search_slots(inner, cfg, m, count.as_deref());
                let switches_x = slots.regex_x;
                let regex_w = m.width(SEARCH_REGEX_LABEL);
                map.search_regex = Some(Spot {
                    hit: Hit::SearchRegex,
                    band: Band::at(switches_x, inner.y, regex_w, inner.h),
                });
                map.search_case = Some(Spot {
                    hit: Hit::SearchCase,
                    band: Band::at(slots.case_x, inner.y, m.width(SEARCH_CASE_LABEL), inner.h),
                });
                // The **needle**: the field the pattern is typed into, from
                // the **same** `search_slots` the painter lays the bar out
                // with. Before this it had no target at all, so a click on it
                // fell through to the terminal behind the bar.
                map.search_needle = Some(Spot {
                    hit: Hit::SearchNeedle,
                    band: Band::at(slots.text_x, inner.y, slots.field_w, inner.h),
                });
                // The strip's **three buttons**, from the **same**
                // `search_slots` the painter paints them from: a mark drawn in
                // one place and pressed in another is the defect this map exists
                // to prevent, and the buttons are the ones a person aims at when
                // the search has found twelve lines.
                map.search_prev = Some(Spot {
                    hit: Hit::SearchPrev,
                    band: slots.prev,
                });
                map.search_next = Some(Spot {
                    hit: Hit::SearchNext,
                    band: slots.next,
                });
                map.search_close = Some(Spot {
                    hit: Hit::SearchClose,
                    band: slots.close,
                });
            }
        }
    }
}

/// The open panel's buttons and rows.
pub(super) fn hit_modal(
    map: &mut HitMap,
    m: &Measurer<'_>,
    l: &Layout,
    cfg: &ChromeConfig,
    state: &ChromeState<'_>,
) {
    let m = &modal_measurer(m, cfg);
    // --- the open panel's buttons --------------------------
    //
    // **From the same [`modal_button_bands`] the painter calls**, and numbered over the
    // whole panel rather than over the visible page, because that is the numbering
    // `Modal::button_at` answers with. A panel scrolled by two rows would otherwise hand
    // a click on its first visible button to the button two rows above where it is
    // drawn — which is the "drawn in one place, pressed in another" defect this map
    // exists to prevent.
    //
    // A button in a row that is **scrolled off the panel** is not a target: the painter
    // does not draw it, and a target for something undrawn is a click that does nothing.
    if let Some(mp) = state.modal.as_ref() {
        let geo = modal_geometry_with_help(
            l,
            cfg,
            m,
            mp.title,
            mp.rows,
            mp.scroll,
            mp.origin,
            mp.help_visible,
        );
        // The same label columns the painter lays the rows out with.
        let label_columns = input_label_columns(mp.rows, m, modal_wrap_width(l, cfg), cfg);
        // The **title bar and its close control** come first: the close is drawn
        // **inside** the bar, and the hit test takes the first band that contains the
        // point, so the smaller control must be pushed first or it could never be
        // pressed. A window frame has no in-panel close and no drag bar: the OS frame
        // owns both.
        if geo.frame.client().is_none() {
            map.modal_buttons.push(Spot {
                hit: Hit::ModalClose,
                band: modal_close_band(&geo, cfg, m),
            });
            map.modal_buttons.push(Spot {
                hit: Hit::ModalHelpToggle,
                band: modal_help_band(&geo, cfg, m),
            });
            map.modal_buttons.push(Spot {
                hit: Hit::ModalTitleBar,
                band: modal_title_band(&geo, cfg, m),
            });
        } else if !geo.help_band.is_empty() {
            // The help toggle stands in the footer, and the window keeps it.
            map.modal_buttons.push(Spot {
                hit: Hit::ModalHelpToggle,
                band: geo.help_band,
            });
        }
        // --- the sheet's tabs ----------------------------
        //
        // **Before** the row bands, for the first-band-wins rule: the strip is
        // one focusable row (`Hit::ModalRow`), and its four tabs are four
        // targets inside that row's band — pushed first, they answer; pushed
        // after, the row band would swallow every one of them. The bands are
        // [`sheet_layout`]'s call to `category_strip`, the same answer the
        // painter draws with, and a tab the strip does not show is not a
        // target for the reason a scrolled-off button is not.
        //
        // The sheet's **foot** lands in the buttons loop below: for a sheet's
        // rows, the **last** row's bands are [`sheet_layout`]'s (the page's
        // right-aligned `OK · Cancel · Apply`) instead of
        // [`modal_button_bands`] — what is drawn is what is pressed.
        let sheet = sheet_facts(mp.rows).map(|facts| {
            sheet_layout(
                l,
                cfg,
                m,
                mp.title,
                mp.rows,
                mp.scroll,
                mp.origin,
                &facts.titles,
                &facts.legends,
                &facts.counts,
            )
        });
        if let Some(layout) = &sheet {
            for tab in &layout.tabs.tabs {
                if !tab.visible || tab.band.is_empty() {
                    continue;
                }
                map.modal_buttons.push(Spot {
                    hit: Hit::SheetTab(tab.index),
                    band: tab.band,
                });
            }
            // The strip's own two arrows, when the sheet's four parts do not
            // fit the plate. They are the **only** door to a part the plate
            // cannot show, and they are pushed **before** the row bands for
            // the reason the tabs are: the hit test takes the first band that
            // contains the point, and the row band would swallow them.
            for (arrow, hit) in [
                (layout.tabs.left_arrow, Hit::SheetPrev),
                (layout.tabs.right_arrow, Hit::SheetNext),
            ] {
                if let Some(band) = arrow {
                    if !band.is_empty() {
                        map.modal_buttons.push(Spot { hit, band });
                    }
                }
            }
        }
        let from = mp.scroll.min(mp.rows.len());
        hit_modal_buttons(map, m, cfg, mp, &geo, sheet.as_ref(), from, &label_columns);
        hit_modal_selects(map, m, cfg, mp, &geo, &label_columns, from);
        hit_modal_lists(map, m, cfg, mp, &geo, from);
        hit_modal_column_separators(map, cfg, mp, &geo, m);
        hit_modal_rows(map, cfg, mp, &geo, m, &label_columns, from);
    }
}

/// The **column separators** of a table dialog's header, as a strip around each
/// separator where the painter draws its hairline.
fn hit_modal_column_separators(
    map: &mut HitMap,
    cfg: &ChromeConfig,
    mp: &ModalPanel<'_>,
    geo: &PanelGeometry,
    m: &Measurer<'_>,
) {
    let Some(header) = mp
        .rows
        .iter()
        .position(|r| matches!(r, crate::modal::ModalRow::ColumnHeader(_)))
    else {
        return;
    };
    let Some(band) = modal_row_band(geo, cfg, m, header) else {
        return;
    };
    let grip = 5.0 * cfg.scale.max(1.0);
    for (sx, column, _) in modal_draw::table_separators(mp.rows, m, cfg, &band) {
        map.modal_buttons.push(Spot {
            hit: Hit::ModalColumnSeparator {
                row: header,
                column,
            },
            band: Band::at(sx - grip, band.y, grip * 2.0, band.h),
        });
    }
}

/// The open panel's buttons, numbered over the whole panel.
#[allow(
    clippy::too_many_arguments,
    reason = "the hit map's context (map, measurer, chrome, rows, columns) plus the row facts; a request struct would only rename them"
)]
fn hit_modal_buttons(
    map: &mut HitMap,
    m: &Measurer<'_>,
    cfg: &ChromeConfig,
    mp: &ModalPanel<'_>,
    geo: &PanelGeometry,
    sheet: Option<&SheetLayout>,
    from: usize,
    label_columns: &[f32],
) {
    let foot_row = sheet.map(|_| mp.rows.len() - 1);
    let foot_bands = sheet.map(|layout| layout.foot_buttons);
    let columns = form_columns_for(mp.rows, m, cfg, geo.band.w - geo.rail_w);
    // The panel's own label column, for an inline action row of a panel with
    // no form columns.
    let label_column = label_columns.iter().copied().fold(0.0f32, f32::max);
    let mut ordinal = 0usize;
    for (i, row) in mp.rows.iter().enumerate() {
        let crate::modal::ModalRow::Buttons { buttons, .. } = row else {
            continue;
        };
        // The sheet's **foot**: the page's right-aligned bands are the
        // pressed places, and they keep the panel's flat numbering — a slot
        // the foot is too narrow for was never drawn, so it never becomes a
        // target (empty bands are skipped, as above).
        if i >= from && foot_row == Some(i) {
            if let Some(slots) = foot_bands {
                for (slot_index, slot) in slots.iter().enumerate().take(buttons.len()) {
                    if let Some(band) = slot {
                        if !band.is_empty() {
                            map.modal_buttons.push(Spot {
                                hit: Hit::ModalButton(ordinal + slot_index),
                                band: *band,
                            });
                        }
                    }
                }
            }
            ordinal += buttons.len();
            continue;
        }
        if i >= from {
            if let Some(band) = modal_row_band(geo, cfg, m, i) {
                // **One number per button**, advancing inside the row.
                //
                // Pushing every button of a row with the row's own
                // ordinal would give a three-button dialog three targets all named
                // `ModalButton(0)` and clicking "Connect" would answer "cancel" — the
                // "drawn in one place, pressed in another" defect this map exists to
                // prevent, in the one place it was written to prevent it.
                //
                // `base + i` is also the right number for the row's **own** numbering
                // (`Modal::button_at`) even though a button can be **dropped** for not
                // fitting: [`modal_button_bands`] stops at the first one that does not
                // fit, so what is drawn is always a **prefix** of the row's buttons, and
                // the n-th drawn button is the n-th button. A dropped button is simply
                // never a target.
                //
                // The **paint order** is why the number is the button's **own** index
                // and not the place it is painted in: a foot is painted in the role
                // order, and the target of a band is the button the band holds.
                let base = ordinal;
                // The **foot's buttons** stand in the **lower** part of the
                // foot's band: the note's line — when it has one — stands
                // above them.
                let band = if i + 1 == mp.rows.len() {
                    modal_foot_buttons_band(geo, cfg).unwrap_or(band)
                } else {
                    modal_draw::inline_action_band(
                        &band,
                        columns.as_ref(),
                        is_trailing_row(row),
                        label_column,
                    )
                };
                for (index, b) in modal_button_spots_in(
                    m,
                    cfg,
                    &band,
                    buttons,
                    // The panel's **foot**: its last row of buttons.
                    i + 1 == mp.rows.len(),
                )
                .into_iter()
                {
                    if !b.is_empty() {
                        map.modal_buttons.push(Spot {
                            hit: Hit::ModalButton(base + index),
                            band: b,
                        });
                    }
                }
            }
        }
        ordinal += buttons.len();
    }
}

/// The open panel's `Select` rows.
fn hit_modal_selects(
    map: &mut HitMap,
    m: &Measurer<'_>,
    cfg: &ChromeConfig,
    mp: &ModalPanel<'_>,
    geo: &PanelGeometry,
    label_columns: &[f32],
    from: usize,
) {
    // --- the open panel's `Select` rows --------------------
    //
    // **The same geometry the painter draws them with**, through
    // [`select_layout`]: a target that is not where the arrow is drawn is the
    // "drawn in one place, pressed in another" defect this map exists to
    // prevent, in its newest form.
    //
    // The two targets are the **thirds of the value's own group** — the arrows
    // and the text between them — and not the thirds of the whole row: the
    // row's left part is the row's *name*, and a click on the word
    // "Density" that changed the density would be a control nobody expects.
    //
    // The group is the **longest** option plus its arrows, the same function the
    // painter draws it with, so the arrows' targets cannot move when the value
    // steps.
    for (i, row) in mp.rows.iter().enumerate().skip(from) {
        let crate::modal::ModalRow::Select { options, .. } = row else {
            continue;
        };
        if options.is_empty() {
            continue;
        }
        let Some(band) = modal_row_band(geo, cfg, m, i) else {
            continue;
        };
        let widest_w = options
            .iter()
            .map(|o| m.width(o.display()))
            .fold(0.0f32, f32::max);
        // The **same** layout the painter draws the group with: a panel
        // with groups is a **form** and has the form page's own columns,
        // while a panel without them keeps the panel's own.
        //
        // The two paths measure the group differently — the form's one
        // field width against the panel's column — and a target that is
        // not the drawn control is the "drawn in one place, pressed in
        // another" defect this map exists to prevent.
        let layout = match form_columns_for(mp.rows, m, cfg, geo.band.w - geo.rail_w) {
            Some(columns) => select_layout_in_panel_form(m, cfg, &band, &columns),
            None => select_layout_in(m, cfg, &band, widest_w, label_columns[i]),
        };
        // The **whole control** is the target: a click on it opens the
        // shared list, and the list is the only way a value is chosen — the
        // stepper's two arrows are gone.
        if layout.field.is_empty() {
            continue;
        }
        map.modal_buttons.push(Spot {
            hit: Hit::ModalSelect { row: i },
            band: layout.field,
        });
    }
}

/// The open panel's list rows.
fn hit_modal_lists(
    map: &mut HitMap,
    m: &Measurer<'_>,
    cfg: &ChromeConfig,
    mp: &ModalPanel<'_>,
    geo: &PanelGeometry,
    from: usize,
) {
    // --- the open panel's **list rows** --------------------
    //
    // **One target per visible item**, and the bands come from
    // [`modal_list_item_bands`] — the same function the painter draws them
    // with. An item drawn at one place and pressed at another is the "drawn in
    // one place, pressed in another" defect this map exists to prevent, in its
    // newest form.
    //
    // Only the items that are **drawn** are targets: the list's own scroll
    // decides which items are on the screen, and a target for an item that is
    // not there is a click that does nothing.
    for (i, row) in mp.rows.iter().enumerate().skip(from) {
        let crate::modal::ModalRow::List {
            items,
            scroll,
            visible,
            ..
        } = row
        else {
            continue;
        };
        let Some(band) = modal_row_band(geo, cfg, m, i) else {
            continue;
        };
        let visible = &super::modal_draw::modal_list_visible_in(m, &band, *visible);
        // The list's **scrollbar**: the items stop before it, and the
        // thumb is a target of its own — a bar that cannot be pressed is a
        // picture of a control.
        let bar_w = if modal_list_scrollbar(cfg, &band, items.len(), *scroll, *visible).is_some() {
            modal_list_scrollbar_width(cfg)
        } else {
            0.0
        };
        for (index, item_band) in
            modal_list_item_bands(m, &band, items.len(), *scroll, *visible, bar_w)
        {
            map.modal_buttons.push(Spot {
                hit: Hit::ModalListItem { row: i, index },
                band: item_band,
            });
        }
        if let Some(thumb) = modal_list_scrollbar(cfg, &band, items.len(), *scroll, *visible) {
            map.modal_buttons.push(Spot {
                hit: Hit::ModalListScroll { row: i },
                band: thumb,
            });
        }
    }
}

/// The open panel's focusable rows, after their own controls.
fn hit_modal_rows(
    map: &mut HitMap,
    cfg: &ChromeConfig,
    mp: &ModalPanel<'_>,
    geo: &PanelGeometry,
    m: &Measurer<'_>,
    label_columns: &[f32],
    from: usize,
) {
    // --- the open panel's **focusable rows** --------------
    //
    // **After** the row's own controls, and that order is the rule: the hit
    // test takes the **first** band that contains the point, and a button,
    // a select's arrow and a list's item are all **inside** their row's
    // band. A row band pushed first would swallow every one of them — the
    // "drawn in one place, pressed in another" defect this map exists to
    // prevent, in its newest form.
    //
    // The bands come from [`modal_row_band`] — the same function the
    // painter draws the row with — so a row that is **scrolled off** the
    // panel is not a target: the painter does not draw it, and a target
    // for something undrawn is a click that does nothing.
    for i in geo
        .nav_row
        .filter(|nav| *nav < from)
        .into_iter()
        .chain(from..mp.rows.len())
    {
        // A nav list's items are targets of their own (the list-item hit).
        if let crate::modal::ModalRow::Nav { items, .. } = &mp.rows[i] {
            if let Some(band) = modal_row_band(geo, cfg, m, i) {
                for (j, item) in modal_draw::nav_item_bands(cfg, &band, items.len())
                    .into_iter()
                    .enumerate()
                {
                    map.modal_buttons.push(Spot {
                        hit: Hit::ModalListItem { row: i, index: j },
                        band: item,
                    });
                }
            }
            continue;
        }
        if !mp.rows[i].focusable() {
            continue;
        }
        let Some(band) = modal_row_band(geo, cfg, m, i) else {
            continue;
        };
        if let crate::modal::ModalRow::Tags { tags, .. } = &mp.rows[i] {
            for (j, (chip, remove)) in modal_draw::tag_chip_bands(
                m,
                &band,
                tags,
                modal_draw::tags_label_column(
                    form_columns_for(mp.rows, m, cfg, geo.band.w - geo.rail_w).as_ref(),
                    label_columns.get(i).copied().unwrap_or(0.0),
                ),
            )
            .into_iter()
            .enumerate()
            {
                map.modal_buttons.push(Spot {
                    hit: Hit::ModalTagRemove(i, j),
                    band: remove,
                });
                map.modal_buttons.push(Spot {
                    hit: Hit::ModalTagFilter(i, j),
                    band: chip,
                });
            }
        }
        map.modal_buttons.push(Spot {
            hit: Hit::ModalRow(i),
            band,
        });
    }
}

/// The status strip's side cells.
fn hit_status(
    map: &mut HitMap,
    m: &Measurer<'_>,
    l: &Layout,
    cfg: &ChromeConfig,
    state: &ChromeState<'_>,
) {
    // The status strip's side cells that are targets: the bands the painter draws
    // them in, from the same function.
    if !l.status_bar.is_empty() {
        let facts = status_facts(&state.status);
        let clock_left = status_clock_left(m, cfg, &l.status_bar, &facts);
        let (cells, _) = status_side_cells(m, cfg, &l.status_bar, &facts, clock_left);
        for (kind, _, cell) in cells {
            let hit = match kind {
                StatusCellKind::Latency => continue,
                StatusCellKind::Legacy => Hit::StatusLegacy,
                StatusCellKind::Tunnels => Hit::StatusTunnels,
                StatusCellKind::Recording => Hit::StatusRecording,
                StatusCellKind::Details => Hit::StatusDetails,
            };
            map.status_cells.push(Spot {
                hit,
                band: cell.band,
            });
        }
    }
}

/// The **form columns** of a panel, when the panel is a form.
///
/// A panel with a **group** is a form: it has the one label column and the one
/// field width of the form page, and its controls are laid out with the form
/// page's own arithmetic. A panel without groups keeps the panel's own.
///
/// The painter asks the same question with the same answer
/// (`chrome::modal_draw`'s own `form_columns`), and the two are here because a
/// target that is not the drawn control is the defect the hit map exists to
/// prevent.
pub(super) fn form_columns_for(
    rows: &[crate::modal::ModalRow],
    m: &Measurer,
    cfg: &ChromeConfig,
    panel_w: f32,
) -> Option<crate::form_page::FormColumns> {
    if !rows
        .iter()
        .any(|row| matches!(row, crate::modal::ModalRow::Group(_)))
    {
        return None;
    }
    let inner_w = (panel_w - 2.0 * modal_pad(cfg)).max(0.0);
    Some(crate::form_page::form_columns(
        inner_w,
        crate::form_page::form_label_column(rows, m, cfg),
        cfg,
    ))
}
