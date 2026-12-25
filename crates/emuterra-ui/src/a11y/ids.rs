use super::*;

/// The roles a keyboard can land on.
///
/// ## Why this is a list and not a rule
///
/// AccessKit has no "focusable" flag: the platform decides what the focus ring
/// can land on from the **role**. So "is this node on the keyboard's path?" is
/// a question about the role, and the answer is a table — the same shape as
/// every other place in this program where a platform decides and the program
/// has to say what it expects.
pub const FOCUSABLE: &[Role] = &[
    Role::Button,
    Role::DefaultButton,
    Role::CheckBox,
    Role::RadioButton,
    Role::ComboBox,
    Role::EditableComboBox,
    Role::Link,
    Role::ListItem,
    Role::ListBoxOption,
    Role::MenuItem,
    Role::MenuItemCheckBox,
    Role::MenuItemRadio,
    Role::PasswordInput,
    Role::ScrollBar,
    Role::SearchInput,
    Role::Slider,
    Role::SpinButton,
    Role::Splitter,
    Role::Switch,
    Role::Tab,
    Role::Terminal,
    Role::TextInput,
    Role::TreeItem,
];

/// The roles whose **contents** a screen reader reads.
///
/// ## Why this is a list of its own
///
/// Because a **dialog** is a focus container: the reader moves into it and
/// reads what is inside it, and a heading inside a dialog is read even though
/// the heading itself is not something the keyboard lands on. So a node is on
/// the keyboard path when it is focusable, or when it is **inside** something
/// that is focusable or is one of these.
/// The roles a screen reader **moves into** — the nodes whose contents it
/// reads.
///
/// A **dialog** is one: the reader moves into it and reads what is inside it.
///
/// A **list** is one too, and the reason is the difference between the
/// **page** and the **sheet**: the sheet's rows sit in a dialog and the
/// page's rows sit in a list, and a **group row** — a list box, a row of
/// buttons — is neither a control a keyboard can land on nor a thing a
/// reader reads on its own. It is reachable only through the list that
/// holds it, so the list has to be a container: without it the page's list
/// box and the page's buttons were rows the pointer could reach and the
/// keyboard could not.
pub const CONTAINERS: &[Role] = &[Role::Dialog, Role::List];

/// The kinds of node — and the number each kind's ids start at.
///
/// ## Why the list is a macro
///
/// Because [`Kind::ALL`] has to be **complete**, and a list written by hand
/// can be a list that forgot one. The macro writes the enum and the list at
/// once, so a kind that exists is a kind the list holds, and the ids are
/// numbered in the order the kinds are declared.
///
/// The kinds, in reading order: the window, the menu bar and its open
/// drop-down, the toolbar, the strip of the side tabs, the quick-connect
/// field, the session tree, the SFTP pane, the strip of the open tabs, the
/// Home page, the sidebar's empty state, the terminal, the splitter and the
/// pane dividers, the scrollbar and the pill, the context menu and its
/// submenu, the dialog, and the status strip.
macro_rules! kinds {
    ($( $variant:ident ),* $(,)?) => {
        /// What kind of node a hit is — and the number each kind's ids start at.
        ///
        /// The **number** is the point: a node's id is `(kind << 48) | index`,
        /// so two kinds can never collide and a screen reader's focus follows a
        /// node from one update to the next.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        #[repr(u32)]
        pub enum Kind {
            $( $variant ),*
        }

        impl Kind {
            /// Every kind, in the order the ids are numbered.
            pub const ALL: &'static [Kind] = &[ $( Kind::$variant ),* ];
        }
    };
}

kinds! {
    Window,
    MenuBar,
    MenuItem,
    MenuDropDown,
    MenuRow,
    Toolbar,
    ToolbarButton,
    SideTabs,
    SideTab,
    Tree,
    TreeRow,
    TreeDot,
    TreeBadge,
    TreeTag,
    Sftp,
    SftpRow,
    SftpEmpty,
    SftpPath,
    SftpTool,
    Tunnels,
    TunnelRow,
    TunnelAction,
    TunnelAdd,
    StatusLegacy,
    StatusTunnels,
    StatusRecording,
    StatusDetails,
    Macros,
    MacroRow,
    MacroAction,
    Tabs,
    Tab,
    TabClose,
    TabScrollLeft,
    TabScrollRight,
    Tiles,
    TileBody,
    TileCheck,
    TileClose,
    TileExit,
    TilePageLeft,
    TilePageRight,
    NewTab,
    ShellChoice,
    ShellOption,
    Home,
    HomeStart,
    HomeNewSession,
    HomeRecent,
    HomeRecentClear,
    HomeQuickConnect,
    HomeShowHosts,
    HomeStep,
    HomeStepDone,
    HomeStepSkip,
    HomeSkip,
    SidebarEmpty,
    SidebarEmptyNew,
    // The sidebar's **filter box**: the field the host filter is typed into.
    // It is a kind of its own because it is a **control** now — before this
    // the filter filtered the tree and nothing on the screen showed what was
    // typed into it.
    SidebarFilter,
    Terminal,
    // The terminal's **text runs**: one run per **visible row**, so the tree
    // can say where the caret is and what is selected — a caret position is a
    // position *in a run*.
    TerminalRow,
    // A **split pane**: one node per pane of a tab that holds several, named
    // with the identity header the painter draws. A reader that heard only
    // "terminal" four times could not tell the production host from the local
    // shell beside it.
    Pane,
    Splitter,
    PaneDivider,
    Scrollbar,
    JumpToBottom,
    SearchSwitch,
    // The scrollback search's **three buttons**: the pointer's doors onto
    // `Shift+Enter`, `Enter` and `Esc`. They are a kind of their own because
    // they are controls, and a reader that cannot hear which match each one
    // goes to cannot choose.
    SearchNav,
    // The scrollback search's **needle**: the field the pattern is typed into.
    // It is a kind of its own because it is a **control** now: before this it
    // had no target at all, and a control a reader cannot reach is a control
    // nobody can use.
    SearchNeedle,
    ContextMenu,
    ContextItem,
    ContextSubMenu,
    ContextSubItem,
    Dialog,
    DialogTitleBar,
    DialogClose,
    DialogHelpToggle,
    DialogRow,
    DialogTagFilter,
    DialogTagRemove,
    DialogButton,
    DialogSelect,
    DialogListItem,
    // The session sheet's dialog. The strip's row is a tab list and its row
    // has a `Tab` node per tab: the fields and the buttons
    // are the dialog row kinds' own nodes.
    SheetTabs,
    SheetTab,
    // The session property sheet's strip arrows: the **‹** and the **›** that
    // stand at the strip's ends when the sheet's four parts do not fit its
    // plate. They are **buttons** of their own: a reader that cannot hear
    // them cannot reach a part the plate cannot show.
    SheetPrev,
    SheetNext,
    // The Settings page's nodes — its category tabs, its rows, their controls and
    // Resets, its search field and its hits, its scrollbar and its three foot
    // buttons.
    PageTabs,
    PageTab,
    PageRow,
    PageControl,
    PageReset,
    PageSearch,
    PageSearchClear,
    PageKeybindings,
    PageHelpDisclosure,
    PageHit,
    PageScroll,
    PageScrollUp,
    PageScrollDown,
    PageButton,
    // The colour picker: every new target and its node are **paired** — the
    // row's swatch as a button with the effective colour as its value, the
    // sheet's hue band and saturation/value square as sliders, its hex field as
    // a text input and its foot's three buttons. `every_hit_has_a_node`,
    // `every_variant_has_a_node` and `every_hit_has_a_keyboard_path` are the
    // sweep that keeps the promise.
    PageColourChip,
    PageColourHue,
    PageColourSquare,
    PageColourHex,
    PageColourButton,
    // The Files page's nodes — its two panes' rows, its toolbar's buttons,
    // its queue's rows and the queue's own buttons.
    FilesPage,
    FilesRow,
    FilesTool,
    FilesPath,
    FilesQueueRow,
    FilesEmptyAction,
    StateButton,
    FilesOfferRow,
    FilesQueueButton,
    // The **answers** a queue row's question offers.
    FilesQueueAnswer,
    FilesQueueApplyToAll,
    FilesRowAction,
    // The Help page's nodes — its search field, its rows and the link to
    // the build's facts.
    HelpPage,
    HelpSearch,
    HelpRow,
    HelpAbout,
    // The Diagnostics page's nodes — its findings and the two answers in
    // its foot.
    DiagnosticsPage,
    DiagnosticsRow,
    DiagnosticsOpen,
    DiagnosticsCopy,
    // The Commands page's nodes — its rows.
    CommandsPage,
    CommandsRow,
    // The **Hosts page**'s nodes — its filter field, its rows, the door
    // to the Diagnostics page and the foot's four answers.
    HostsPage,
    HostsRow,
    HostsFilter,
    HostsDiagnostics,
    HostsEmptyAction,
    HostsFootButton,
    // The **Keybindings page**'s nodes — its search field, its rows and
    // the foot's two answers.
    KeybindingsPage,
    KeybindingsRow,
    KeybindingsSearch,
    KeybindingsFootButton,
    // The notices — the facts with a lifetime. A notice is a **button**: it
    // can be dismissed, and a reader that could not reach it would be a fact
    // nobody could get rid of.
    Notice,
    // The **page's own close control** — the `✕` in the page's header. It
    // is a **button**: it closes the page, and a reader that could not
    // reach it would be a page nobody could leave.
    PageClose,
    // The **form page** — the ten purposes that are not questions and became
    // pages.
    //
    // The page is **not** a dialog: it is the window's own content, drawn in
    // the band, and the terminal behind it keeps running. So it has its own
    // kinds, and the tree never calls a page a dialog.
    FormPage,
    FormRow,
    FormButton,
    FormSelect,
    FormListItem,
    // The **thumb** of a form page's **scrollbar**: a node of its own,
    // because the thumb is a control a person drags.
    FormScrollThumb,
    // The **thumb** of a **dialog's list** scrollbar: a node of its own,
    // because the thumb is a control a person drags — the same gesture the
    // form page's own thumb answers.
    DialogListScroll,
    Status,
    StatusConnection,
}

/// The number of bits the **index** of a node has.
///
/// The other 48 bits are the kind's number, so the two cannot collide.
pub(super) const INDEX_BITS: u32 = 48;

/// The hits that have **no node**, and the reason each of them has none.
///
/// ## Why the list is here and not in the test
///
/// Because the code that answers *no node* and the code that says **why**
/// must be the same place. The two arms of [`node_id`] that answer `None`
/// are the two this list names, and the **reasons** live here so they are
/// written **once** — the arms point here and the list says why.
///
/// ## What keeps the list and the arms together
///
/// The sweep (`tests/a11y.rs`) reads **this** list and asserts it in **both**
/// directions: a hit **in** the list really has no node — so the list cannot
/// rot — and a hit **not** in the list has one — so a fourth nodeless hit
/// cannot slip in without a reason being written down.
pub const NO_NODE: &[(Hit, &str)] = &[
    (
        Hit::StatusLegacy,
        "the strip's `legacy` cell is a fact: its sentence is published as a label (`Kind::StatusLegacy`), and nothing in it can be pressed",
    ),
    (
        Hit::Nothing,
        "the hit that means *no control*: a node for it would be a control that is not there",
    ),
    (
        Hit::SftpPathArrow,
        "the path box's arrow is a pointer shortcut: the same list opens from the keyboard (`sftp.path_menu_key`); no accessibility work is added in this part (owner)",
    ),
    (
        Hit::SftpHeader(0),
        "a column heading sorts by a click; the sort has a key and no accessibility work is added in this part (owner)",
    ),
    (
        Hit::SftpColumnEdge(0),
        "a column separator is a pointer drag handle, like a table dialog's",
    ),
    (
        Hit::FilesPathArrow(crate::transfer_queue::PaneSide::Local),
        "the page path box's arrow is a pointer shortcut: the same list opens from the keyboard (`sftp.path_menu_key`); no accessibility work is added in this part (owner)",
    ),
    (
        Hit::FilesHeader(crate::transfer_queue::PaneSide::Local, 0),
        "a page column heading sorts by a click; no accessibility work is added in this part (owner)",
    ),
    (
        Hit::FilesColumnEdge(crate::transfer_queue::PaneSide::Local, 0),
        "a page column separator is a pointer drag handle, like a table dialog's",
    ),
    (
        Hit::FilesQueueColumnEdge(0),
        "a queue-table column separator is a pointer drag handle, like the panes' separators",
    ),
    (
        Hit::FilesSplitter,
        "the splitter between the page's panes is a pointer drag handle; the panes are reached from the keyboard with Tab",
    ),
    (
        Hit::FilesCommandDisabled(0),
        "a disabled command-bar button only carries its reason as a tooltip; no accessibility work is added in this part (owner)",
    ),
    (
        Hit::SidebarTransfers,
        "the sidebar's transfer line repeats what the Files page's queue says; no accessibility work is added in this part (owner)",
    ),
    (
        Hit::FilesQueueGrip,
        "the queue table's top edge is a pointer drag handle for its height",
    ),
    (
        Hit::TreeScrollbar,
        "the bookmark list's scrollbar is a pointer drag handle; the keyboard scrolls the list by moving its selection",
    ),
    (
        Hit::SidebarTransfersGrip,
        "the sidebar transfer panel's top edge is a pointer drag handle for its height",
    ),
    (
        Hit::FilesQueueDisclosure(0),
        "a batch's disclosure triangle is a pointer shortcut: Enter on the batch row opens and closes it",
    ),
    (
        Hit::SftpEmpty,
        "the browser's empty space is a **pointer** target (a click gives the pane the keyboard); it is not a control a screen reader lands on",
    ),
    (
        Hit::ModalColumnSeparator { row: 0, column: 0 },
        "a table dialog's column separator is a pointer drag handle; no accessibility work is added",
    ),
];

/// Why this hit has **no node** — and `None` when it has one.
pub fn no_node_reason(hit: &Hit) -> Option<&'static str> {
    NO_NODE.iter().find(|(h, _)| h == hit).map(|(_, why)| *why)
}

/// The node a hit stands for — and `None` for the hit that means *nothing*.
///
/// ## Why it is a pure function
///
/// Because a screen reader follows a node **across** updates. An id that
/// changed when the window redrew would lose the reader's place on every
/// frame, and an id that was allocated in the order the tree happened to be
/// built would change whenever a row appeared above another one. So the id is
/// the **kind** and the **index**, and the tree builder asks this function for
/// every node it makes.
pub fn node_id(hit: &Hit) -> Option<NodeId> {
    let (kind, index) = match *hit {
        // The hit that means "no control" has no node: a node for it would be a
        // control that is not there. The **reason** is in [`NO_NODE`].
        Hit::Nothing => return None,
        Hit::MenuItem(i) => (Kind::MenuItem, i as u64),
        Hit::MenuRow(i) => (Kind::MenuRow, i as u64),
        Hit::ToolbarButton(i) => (Kind::ToolbarButton, i as u64),
        Hit::SideTab(tab) => (Kind::SideTab, side_tab_index(tab) as u64),
        Hit::TreeRow(i) => (Kind::TreeRow, i as u64),
        Hit::TreeDot(i) => (Kind::TreeDot, i as u64),
        Hit::TreeBadge(row, badge) => (Kind::TreeBadge, pack(row as u64, badge as u64)),
        Hit::TreeTag(row, tag) => (Kind::TreeTag, pack(row as u64, tag as u64)),
        // The **Files page**'s rows: the side is packed into the index, so
        // the two panes' rows have **different** ids.
        Hit::FilesRow(side, i) => (Kind::FilesRow, pack(pane_side_index(side) as u64, i as u64)),
        Hit::FilesTool(side, tool) => (
            Kind::FilesTool,
            pack(
                pane_side_index(side) as u64,
                files_page_tool_index(tool) as u64,
            ),
        ),
        Hit::FilesPath(side) => (Kind::FilesPath, pane_side_index(side) as u64),
        Hit::FilesQueueRow(i) => (Kind::FilesQueueRow, i as u64),
        Hit::FilesEmptyAction(side) => (Kind::FilesEmptyAction, pane_side_index(side) as u64),
        Hit::StateButton(surface, button) => {
            (Kind::StateButton, state_button_index(surface, button))
        }
        Hit::FilesOfferRow(i) => (Kind::FilesOfferRow, i as u64),
        Hit::FilesQueueButton(key) => {
            (Kind::FilesQueueButton, files_queue_button_index(key) as u64)
        }
        // The **answers**: the row's own id is the index, so the answer of
        // one row is not the answer of another.
        Hit::FilesQueueAnswer(id, _) => (Kind::FilesQueueAnswer, id),
        Hit::FilesQueueApplyToAll(id) => (Kind::FilesQueueApplyToAll, id),
        Hit::FilesRowAction(id, action) => (Kind::FilesRowAction, id * 8 + action.index()),
        // The **Help page**'s targets: the search field, the row **by its
        // index in the table** (and not in the shown rows, so a row keeps
        // its node while a search filters the others away), and the link to
        // the About facts.
        Hit::HelpSearch => (Kind::HelpSearch, 0),
        Hit::HelpRow(i) => (Kind::HelpRow, i as u64),
        Hit::HelpAbout => (Kind::HelpAbout, 0),
        // The **Diagnostics page**'s targets: the findings by their index in
        // the **findings** (and not in the visible rows, so a row keeps its
        // node while the page scrolls), and the foot's two answers.
        Hit::DiagnosticsRow(i) => (Kind::DiagnosticsRow, i as u64),
        Hit::DiagnosticsOpen => (Kind::DiagnosticsOpen, 0),
        Hit::DiagnosticsCopy => (Kind::DiagnosticsCopy, 0),
        // The **Commands page**'s targets: the rows by their index in the
        // **commands** (and not in the visible rows, so a row keeps its node
        // while the page scrolls).
        Hit::CommandsRow(i) => (Kind::CommandsRow, i as u64),
        // The **Hosts page**'s targets: the rows by their index in the
        // **table** (and not in the visible rows, so a row keeps its node
        // while the page scrolls), the filter field, the Diagnostics door and
        // the foot's buttons.
        Hit::HostsRow(i) => (Kind::HostsRow, i as u64),
        Hit::HostsFilter => (Kind::HostsFilter, 0),
        Hit::HostsDiagnostics => (Kind::HostsDiagnostics, 0),
        Hit::HostsEmptyAction => (Kind::HostsEmptyAction, 0),
        Hit::HostsFootButton(i) => (Kind::HostsFootButton, i as u64),
        // The **Keybindings page**'s targets: the rows by their index in the
        // **table**, the search field and the foot's buttons.
        Hit::KeybindingsRow(i) => (Kind::KeybindingsRow, i as u64),
        Hit::KeybindingsSearch => (Kind::KeybindingsSearch, 0),
        Hit::KeybindingsFootButton(i) => (Kind::KeybindingsFootButton, i as u64),
        // The **notices**, by their index in the stack.
        Hit::Notice(i) => (Kind::Notice, i as u64),
        // The **page's close control**: one node for the page that is
        // showing, and no index — there is one cross on the screen at a
        // time.
        Hit::PageClose => (Kind::PageClose, 0),
        // The **form page**'s targets: the rows by their index in the **form**
        // (and not in the visible rows, so a row keeps its node while the page
        // scrolls), the buttons by the form's own flat numbering, and the two
        // controls inside a row.
        Hit::FormRow(i) => (Kind::FormRow, i as u64),
        Hit::FormButton(ordinal) => (Kind::FormButton, ordinal as u64),
        Hit::FormSelect { row } => (Kind::FormSelect, row as u64),
        Hit::FormListItem { row, index } => (Kind::FormListItem, pack(row as u64, index as u64)),
        Hit::FormScrollThumb => (Kind::FormScrollThumb, 0),
        Hit::SftpRow(i) => (Kind::SftpRow, i as u64),
        // The browser's empty space is a **pointer** target (a click gives
        // the pane the keyboard); it is not a control a screen reader lands
        // on, so it has no node. The **reason** is in [`NO_NODE`].
        Hit::SftpEmpty
        | Hit::SftpPathArrow
        | Hit::SftpHeader(_)
        | Hit::SftpColumnEdge(_)
        | Hit::FilesPathArrow(_)
        | Hit::FilesHeader(..)
        | Hit::FilesColumnEdge(..)
        | Hit::FilesQueueColumnEdge(_)
        | Hit::FilesSplitter
        | Hit::FilesQueueGrip
        | Hit::SidebarTransfersGrip
        | Hit::TreeScrollbar
        | Hit::SidebarTransfers
        | Hit::FilesCommandDisabled(_)
        | Hit::FilesQueueDisclosure(_) => return None,
        Hit::SftpPath => (Kind::SftpPath, 0),
        Hit::SftpTool(tool) => (Kind::SftpTool, sftp_tool_index(tool) as u64),
        Hit::TunnelRow(i) => (Kind::TunnelRow, i as u64),
        Hit::TunnelAction(i, action) => (
            Kind::TunnelAction,
            pack(i as u64, tunnel_action_index(action)),
        ),
        Hit::TunnelAdd => (Kind::TunnelAdd, 0),
        // The strip's `⚠ legacy` cell is a **fact** (the pointer resting on it gets
        // a tooltip); the tree publishes it as a label, not a control.
        Hit::StatusLegacy => return None,
        Hit::StatusTunnels => (Kind::StatusTunnels, 0),
        Hit::StatusRecording => (Kind::StatusRecording, 0),
        Hit::StatusDetails => (Kind::StatusDetails, 0),
        Hit::MacroRow(i) => (Kind::MacroRow, i as u64),
        Hit::MacroAction(action) => (Kind::MacroAction, macro_action_index(action)),
        Hit::Tab(i) => (Kind::Tab, i as u64),
        Hit::TabClose(i) => (Kind::TabClose, i as u64),
        Hit::TabScrollLeft => (Kind::TabScrollLeft, 0),
        Hit::TabScrollRight => (Kind::TabScrollRight, 0),
        Hit::TileBody(tab) => (Kind::TileBody, tab as u64),
        Hit::TileCheck(tab) => (Kind::TileCheck, tab as u64),
        Hit::TileClose(tab) => (Kind::TileClose, tab as u64),
        Hit::TileExit => (Kind::TileExit, 0),
        Hit::TilePageLeft => (Kind::TilePageLeft, 0),
        Hit::TilePageRight => (Kind::TilePageRight, 0),
        Hit::NewTab => (Kind::NewTab, 0),
        Hit::ShellChoice => (Kind::ShellChoice, 0),
        Hit::ShellOption(i) => (Kind::ShellOption, i as u64),
        Hit::HomeStart => (Kind::HomeStart, 0),
        Hit::HomeNewSession => (Kind::HomeNewSession, 0),
        Hit::HomeRecent(i) => (Kind::HomeRecent, i as u64),
        Hit::HomeRecentClear => (Kind::HomeRecentClear, 0),
        Hit::HomeQuickConnect => (Kind::HomeQuickConnect, 0),
        Hit::HomeShowHosts => (Kind::HomeShowHosts, 0),
        Hit::HomeStep(i) => (Kind::HomeStep, i as u64),
        Hit::HomeStepDone(i) => (Kind::HomeStepDone, i as u64),
        Hit::HomeStepSkip(i) => (Kind::HomeStepSkip, i as u64),
        Hit::HomeSkip => (Kind::HomeSkip, 0),
        Hit::SidebarEmpty => (Kind::SidebarEmpty, 0),
        Hit::SidebarEmptyNew => (Kind::SidebarEmptyNew, 0),
        // The sidebar's **filter box**.
        Hit::SidebarFilter => (Kind::SidebarFilter, 0),
        Hit::Terminal => (Kind::Terminal, 0),
        Hit::Splitter => (Kind::Splitter, 0),
        Hit::PaneDivider(i) => (Kind::PaneDivider, i as u64),
        Hit::Scrollbar => (Kind::Scrollbar, 0),
        Hit::JumpToBottom => (Kind::JumpToBottom, 0),
        // The two search switches: `0` is `.*` and `1` is `Aa`, in the bar's own
        // reading order.
        Hit::SearchRegex => (Kind::SearchSwitch, 0),
        Hit::SearchCase => (Kind::SearchSwitch, 1),
        // The strip's three buttons, in the strip's own reading order: previous,
        // next, close.
        Hit::SearchPrev => (Kind::SearchNav, 0),
        Hit::SearchNext => (Kind::SearchNav, 1),
        Hit::SearchClose => (Kind::SearchNav, 2),
        // The scrollback search's **needle**: the field the pattern is
        // typed into.
        Hit::SearchNeedle => (Kind::SearchNeedle, 0),
        Hit::ContextItem(i) => (Kind::ContextItem, i as u64),
        Hit::ContextSubItem(i) => (Kind::ContextSubItem, i as u64),
        Hit::ModalButton(ordinal) => (Kind::DialogButton, ordinal as u64),
        Hit::ModalSelect { row } => (Kind::DialogSelect, row as u64),
        Hit::ModalListItem { row, index } => (Kind::DialogListItem, pack(row as u64, index as u64)),
        Hit::ModalListScroll { row } => (Kind::DialogListScroll, row as u64),
        Hit::ModalTitleBar => (Kind::DialogTitleBar, 0),
        Hit::ModalClose => (Kind::DialogClose, 0),
        Hit::ModalHelpToggle => (Kind::DialogHelpToggle, 0),
        Hit::ModalColumnSeparator { .. } => return None,
        Hit::ModalRow(i) => (Kind::DialogRow, i as u64),
        Hit::ModalTagFilter(row, tag) => (Kind::DialogTagFilter, pack(row as u64, tag as u64)),
        Hit::ModalTagRemove(row, tag) => (Kind::DialogTagRemove, pack(row as u64, tag as u64)),
        // The sheet's four tabs: the index is the tab's place in
        // `session_sheet::Tab::ALL` — the list the strip's row carries, the
        // model's own numbering (`Hit::SheetTab`).
        Hit::SheetTab(i) => (Kind::SheetTab, i as u64),
        // The sheet's strip arrows: one node each, the same way the window's
        // own strip arrows are.
        Hit::SheetPrev => (Kind::SheetPrev, 0),
        Hit::SheetNext => (Kind::SheetNext, 0),
        // The Settings page's foot buttons: the one field button that is a target
        // of its own, with a kind of its own.
        Hit::SettingsButton(button) => (Kind::PageButton, page_button_index(button)),
        // The page's own targets. Each one is the kind naming the
        // **control**, and its index is the one the page's order gives it — the
        // category's place in `SECTIONS`, the row's place in the drawn order.
        Hit::PageCategory(index) => (Kind::PageTab, index as u64),
        Hit::PageRow(index) => (Kind::PageRow, index as u64),
        Hit::PageControl(index) => (Kind::PageControl, index as u64),
        Hit::PageReset(index) => (Kind::PageReset, index as u64),
        Hit::PageSearch => (Kind::PageSearch, 0),
        Hit::PageSearchClear => (Kind::PageSearchClear, 0),
        Hit::PageKeybindings => (Kind::PageKeybindings, 0),
        Hit::PageHelpDisclosure => (Kind::PageHelpDisclosure, 0),
        Hit::PageHit(index) => (Kind::PageHit, index as u64),
        Hit::PageScroll => (Kind::PageScroll, 0),
        Hit::PageScrollUp => (Kind::PageScrollUp, 0),
        Hit::PageScrollDown => (Kind::PageScrollDown, 0),
        // The thumb is **the bar** to a reader: one scrollbar, not two. It is a
        // hit of its own for the pointer and the same node for a
        // screen reader, which is what `Kind::PageScroll` means.
        Hit::PageScrollThumb => (Kind::PageScroll, 0),
        // The colour picker's targets: the chip is the **row's** colour, so its
        // index is the row's place in the drawn order — the same index
        // `Hit::PageRow` and `Hit::PageControl` carry — and the sheet's controls
        // are one each, its foot buttons numbered by the foot's own order.
        Hit::PageColourChip(index) => (Kind::PageColourChip, index as u64),
        Hit::PageColourHue => (Kind::PageColourHue, 0),
        Hit::PageColourSquare => (Kind::PageColourSquare, 0),
        Hit::PageColourHex => (Kind::PageColourHex, 0),
        Hit::PageColourButton(button) => (Kind::PageColourButton, colour_foot_index(button)),
    };
    Some(NodeId(
        ((kind as u64) << INDEX_BITS) | (index & ((1 << INDEX_BITS) - 1)),
    ))
}

/// The kind a hit is — and `None` for the hit that means *nothing*.
///
/// ## Why it is derived from the id and not matched again
///
/// Because a second match over [`Hit`] is a second thing that can disagree
/// with the first. The id carries the kind in its high bits, so the kind is
/// read out of the id the mapping already made.
pub fn kind_of(hit: &Hit) -> Option<Kind> {
    let id = node_id(hit)?.0;
    let index = (id >> INDEX_BITS) as usize;
    Kind::ALL.get(index).copied()
}

/// One hit of each kind — the example the tests use.
///
/// `None` for the kinds that stand for a **group** rather than for a target:
/// the window, the menu bar, the tree, the tab strip. They are not things a
/// person presses, so there is no hit for them.
///
/// ## Why it is a match and not a table
///
/// Because the match is **exhaustive**: a kind added to [`Kind::ALL`] breaks
/// the build here, and the author who fixes it has to say what the kind's
/// example is. A table that forgot a kind would leave that kind untested.
pub fn sample(kind: Kind) -> Option<Hit> {
    match kind {
        Kind::MenuItem => Some(Hit::MenuItem(0)),
        Kind::MenuRow => Some(Hit::MenuRow(0)),
        Kind::ToolbarButton => Some(Hit::ToolbarButton(0)),
        Kind::SideTab => Some(Hit::SideTab(SideTab::Sessions)),
        Kind::TreeRow => Some(Hit::TreeRow(0)),
        Kind::TreeDot => Some(Hit::TreeDot(0)),
        Kind::TreeBadge => Some(Hit::TreeBadge(0, 0)),
        Kind::TreeTag => Some(Hit::TreeTag(0, 0)),
        Kind::FilesRow => Some(Hit::FilesRow(crate::transfer_queue::PaneSide::Local, 0)),
        Kind::FilesTool => Some(Hit::FilesTool(
            crate::transfer_queue::PaneSide::Local,
            crate::chrome::FilesPageTool::Up,
        )),
        Kind::FilesPath => Some(Hit::FilesPath(crate::transfer_queue::PaneSide::Local)),
        Kind::FilesQueueRow => Some(Hit::FilesQueueRow(0)),
        Kind::FilesEmptyAction => Some(Hit::FilesEmptyAction(
            crate::transfer_queue::PaneSide::Local,
        )),
        Kind::StateButton => Some(Hit::StateButton(
            crate::file_state::StateSurface::Sidebar,
            crate::file_state::StateButton::Retry,
        )),
        Kind::FilesOfferRow => Some(Hit::FilesOfferRow(0)),
        Kind::FilesQueueButton => Some(Hit::FilesQueueButton(crate::transfer_queue::PAUSE)),
        Kind::HelpSearch => Some(Hit::HelpSearch),
        Kind::HelpRow => Some(Hit::HelpRow(0)),
        Kind::HelpAbout => Some(Hit::HelpAbout),
        Kind::DiagnosticsRow => Some(Hit::DiagnosticsRow(0)),
        Kind::DiagnosticsOpen => Some(Hit::DiagnosticsOpen),
        Kind::DiagnosticsCopy => Some(Hit::DiagnosticsCopy),
        Kind::CommandsRow => Some(Hit::CommandsRow(0)),
        Kind::HostsRow => Some(Hit::HostsRow(0)),
        Kind::HostsFilter => Some(Hit::HostsFilter),
        Kind::HostsDiagnostics => Some(Hit::HostsDiagnostics),
        Kind::HostsEmptyAction => Some(Hit::HostsEmptyAction),
        Kind::HostsFootButton => Some(Hit::HostsFootButton(0)),
        Kind::KeybindingsRow => Some(Hit::KeybindingsRow(0)),
        Kind::KeybindingsSearch => Some(Hit::KeybindingsSearch),
        Kind::KeybindingsFootButton => Some(Hit::KeybindingsFootButton(0)),
        Kind::Notice => Some(Hit::Notice(0)),
        Kind::PageClose => Some(Hit::PageClose),
        Kind::FilesQueueAnswer => Some(Hit::FilesQueueAnswer(
            0,
            crate::transfer_queue::ConflictAnswer::Overwrite,
        )),
        Kind::FilesQueueApplyToAll => Some(Hit::FilesQueueApplyToAll(0)),
        Kind::FilesRowAction => Some(Hit::FilesRowAction(0, crate::chrome::RowAction::Pause)),
        Kind::SftpRow => Some(Hit::SftpRow(0)),
        Kind::SftpPath => Some(Hit::SftpPath),
        Kind::SftpTool => Some(Hit::SftpTool(crate::chrome::SftpTool::Up)),
        Kind::TunnelRow => Some(Hit::TunnelRow(0)),
        Kind::TunnelAction => Some(Hit::TunnelAction(0, TunnelAction::Start)),
        Kind::TunnelAdd => Some(Hit::TunnelAdd),
        Kind::StatusTunnels => Some(Hit::StatusTunnels),
        Kind::StatusRecording => Some(Hit::StatusRecording),
        Kind::StatusDetails => Some(Hit::StatusDetails),
        Kind::MacroRow => Some(Hit::MacroRow(0)),
        Kind::MacroAction => Some(Hit::MacroAction(crate::chrome::MacroAction::Record)),
        Kind::Tab => Some(Hit::Tab(0)),
        Kind::TabClose => Some(Hit::TabClose(0)),
        Kind::TabScrollLeft => Some(Hit::TabScrollLeft),
        Kind::TabScrollRight => Some(Hit::TabScrollRight),
        Kind::ShellChoice => Some(Hit::ShellChoice),
        Kind::ShellOption => Some(Hit::ShellOption(0)),
        Kind::TileBody => Some(Hit::TileBody(0)),
        Kind::TileCheck => Some(Hit::TileCheck(0)),
        Kind::TileClose => Some(Hit::TileClose(0)),
        Kind::TileExit => Some(Hit::TileExit),
        Kind::TilePageLeft => Some(Hit::TilePageLeft),
        Kind::TilePageRight => Some(Hit::TilePageRight),
        Kind::NewTab => Some(Hit::NewTab),
        Kind::HomeStart => Some(Hit::HomeStart),
        Kind::HomeNewSession => Some(Hit::HomeNewSession),
        Kind::HomeRecent => Some(Hit::HomeRecent(0)),
        Kind::HomeRecentClear => Some(Hit::HomeRecentClear),
        Kind::HomeQuickConnect => Some(Hit::HomeQuickConnect),
        Kind::HomeShowHosts => Some(Hit::HomeShowHosts),
        Kind::HomeStep => Some(Hit::HomeStep(0)),
        Kind::HomeStepDone => Some(Hit::HomeStepDone(0)),
        Kind::HomeStepSkip => Some(Hit::HomeStepSkip(0)),
        Kind::HomeSkip => Some(Hit::HomeSkip),
        Kind::SidebarEmpty => Some(Hit::SidebarEmpty),
        Kind::SidebarEmptyNew => Some(Hit::SidebarEmptyNew),
        // The sidebar's **filter box**.
        Kind::SidebarFilter => Some(Hit::SidebarFilter),
        Kind::Terminal => Some(Hit::Terminal),
        // The terminal's **text runs** are not a target: nobody presses a
        // row of the terminal's text, and the run is a **position** the caret
        // and the selection are named in.
        Kind::TerminalRow => None,
        // A split pane is a **container**, not a target: nobody presses a pane,
        // and its name is the header's own text.
        Kind::Pane => None,
        Kind::Splitter => Some(Hit::Splitter),
        Kind::PaneDivider => Some(Hit::PaneDivider(0)),
        Kind::Scrollbar => Some(Hit::Scrollbar),
        Kind::JumpToBottom => Some(Hit::JumpToBottom),
        Kind::SearchSwitch => Some(Hit::SearchRegex),
        Kind::SearchNav => Some(Hit::SearchPrev),
        // The scrollback search's **needle**.
        Kind::SearchNeedle => Some(Hit::SearchNeedle),
        Kind::ContextItem => Some(Hit::ContextItem(0)),
        Kind::ContextSubItem => Some(Hit::ContextSubItem(0)),
        Kind::DialogButton => Some(Hit::ModalButton(0)),
        Kind::DialogSelect => Some(Hit::ModalSelect { row: 0 }),
        Kind::DialogListItem => Some(Hit::ModalListItem { row: 0, index: 0 }),
        Kind::DialogListScroll => Some(Hit::ModalListScroll { row: 0 }),
        Kind::DialogTitleBar => Some(Hit::ModalTitleBar),
        Kind::DialogClose => Some(Hit::ModalClose),
        Kind::DialogHelpToggle => Some(Hit::ModalHelpToggle),
        Kind::DialogRow => Some(Hit::ModalRow(0)),
        Kind::DialogTagFilter => Some(Hit::ModalTagFilter(0, 0)),
        Kind::DialogTagRemove => Some(Hit::ModalTagRemove(0, 0)),
        // The **form page**'s kinds.
        Kind::FormRow => Some(Hit::FormRow(0)),
        Kind::FormButton => Some(Hit::FormButton(0)),
        Kind::FormSelect => Some(Hit::FormSelect { row: 0 }),
        Kind::FormListItem => Some(Hit::FormListItem { row: 0, index: 0 }),
        Kind::FormScrollThumb => Some(Hit::FormScrollThumb),
        // The sheet's kinds: the tabs are a target each (the index is the tab's
        // own), the list is a group.
        Kind::SheetTab => Some(Hit::SheetTab(0)),
        Kind::SheetPrev => Some(Hit::SheetPrev),
        Kind::SheetNext => Some(Hit::SheetNext),
        // The page's own kinds.
        Kind::PageTab => Some(Hit::PageCategory(0)),
        Kind::PageRow => Some(Hit::PageRow(0)),
        Kind::PageControl => Some(Hit::PageControl(0)),
        Kind::PageReset => Some(Hit::PageReset(0)),
        Kind::PageSearch => Some(Hit::PageSearch),
        Kind::PageSearchClear => Some(Hit::PageSearchClear),
        Kind::PageKeybindings => Some(Hit::PageKeybindings),
        Kind::PageHelpDisclosure => Some(Hit::PageHelpDisclosure),
        Kind::PageHit => Some(Hit::PageHit(0)),
        Kind::PageScroll => Some(Hit::PageScroll),
        Kind::PageScrollUp => Some(Hit::PageScrollUp),
        Kind::PageScrollDown => Some(Hit::PageScrollDown),
        Kind::PageButton => Some(Hit::SettingsButton(crate::settings_page::PageButton::Ok)),
        // The colour picker (settings-input **T8**): the chip is the row's colour
        // and the sheet's own targets are one each, numbered by the foot's order.
        Kind::PageColourChip => Some(Hit::PageColourChip(0)),
        Kind::PageColourHue => Some(Hit::PageColourHue),
        Kind::PageColourSquare => Some(Hit::PageColourSquare),
        Kind::PageColourHex => Some(Hit::PageColourHex),
        Kind::PageColourButton => Some(Hit::PageColourButton(crate::settings_page::ColourFoot::Ok)),
        // The groups.
        Kind::Window
        | Kind::MenuBar
        | Kind::MenuDropDown
        | Kind::Toolbar
        | Kind::SideTabs
        | Kind::Tree
        | Kind::Sftp
        | Kind::SftpEmpty
        | Kind::Tunnels
        | Kind::Macros
        | Kind::Tabs
        | Kind::Tiles
        | Kind::Home
        | Kind::ContextMenu
        | Kind::ContextSubMenu
        | Kind::Dialog
        | Kind::SheetTabs
        | Kind::PageTabs
        | Kind::FilesPage
        | Kind::HelpPage
        | Kind::DiagnosticsPage
        | Kind::CommandsPage
        | Kind::HostsPage
        | Kind::KeybindingsPage
        | Kind::FormPage
        | Kind::StatusLegacy
        | Kind::StatusConnection
        | Kind::Status => None,
    }
}

/// The node of a kind and an index — the same arithmetic [`node_id`] does.
///
/// The **one** place an id is made, so the builder and the tests cannot
/// disagree about which node is which.
pub(super) fn id_of(kind: Kind, index: u64) -> NodeId {
    NodeId(((kind as u64) << INDEX_BITS) | (index & ((1 << INDEX_BITS) - 1)))
}

/// Two numbers in one index: the row in the high half, the item in the low.
pub(super) fn pack(high: u64, low: u64) -> u64 {
    (high << 24) | (low & 0xff_ffff)
}

/// The side tab's place in [`crate::chrome::SIDE_TABS`].
///
/// The **value** and not an index, for the reason `SideTab` exists: the strip's
/// order is `SIDE_TABS`, so an index would be a second thing that can disagree
/// with it.
pub(super) fn side_tab_index(tab: SideTab) -> usize {
    crate::chrome::SIDE_TABS
        .iter()
        .position(|t| *t == tab)
        .unwrap_or_default()
}

/// A tunnel row's action, as a number — so the node of the *Start* button and
/// the node of the *Stop* button are two nodes and not one.
///
/// The two actions are the same **kind** of thing and the row is the same row,
/// so the pair `(row, action)` is what the index holds.
///
/// The **macros panel**'s four actions, and the number each of them has.
///
/// The four are four **different** things, so each has a number of its own:
/// a screen reader that called *Play* and *Delete* the same node would be
/// telling a person that two buttons are one.
pub(super) fn macro_action_index(action: crate::chrome::MacroAction) -> u64 {
    match action {
        crate::chrome::MacroAction::Record => 0,
        crate::chrome::MacroAction::Stop => 1,
        crate::chrome::MacroAction::Play => 2,
        crate::chrome::MacroAction::Delete => 3,
    }
}

/// The number the **tunnels panel**'s two actions have.
///
/// The two actions are the same **kind** of thing and the row is the same row,
/// so the pair `(row, action)` is what the index holds.
pub(super) fn tunnel_action_index(action: TunnelAction) -> u64 {
    match action {
        TunnelAction::Start => 0,
        TunnelAction::Stop => 1,
    }
}

/// The number the Settings page's **three foot buttons** have.
///
/// The three are three different things — OK writes and leaves, Apply writes and
/// stays, Cancel throws the transaction away — so a node per button and not one
/// node named "button".
pub(super) fn page_button_index(button: crate::settings_page::PageButton) -> u64 {
    use crate::settings_page::PageButton;
    match button {
        PageButton::Ok => 0,
        PageButton::Cancel => 1,
        PageButton::Apply => 2,
    }
}

/// The number the colour sheet's **three foot buttons** have (settings-input
/// **T8**). Cancel closes and restores, Reset writes the inherit, OK writes the
/// picked colour — three different things, so three nodes, the reason
/// [`page_button_index`] is a function and not a constant.
pub(super) fn colour_foot_index(button: crate::settings_page::ColourFoot) -> u64 {
    use crate::settings_page::ColourFoot;
    match button {
        ColourFoot::Cancel => 0,
        ColourFoot::Reset => 1,
        ColourFoot::Ok => 2,
    }
}

/// The number the **SFTP toolbar**'s five buttons have — their place in
/// [`crate::chrome::SFTP_TOOLS`], so the painter, the map and the screen reader
/// cannot order them three different ways.
pub(super) fn sftp_tool_index(tool: crate::chrome::SftpTool) -> usize {
    crate::chrome::SFTP_TOOLS
        .iter()
        .position(|t| *t == tool)
        .unwrap_or(crate::chrome::SFTP_TOOLS.len())
}

/// The number a state block's button has: the surface, then the button.
pub(super) fn state_button_index(
    surface: crate::file_state::StateSurface,
    button: crate::file_state::StateButton,
) -> u64 {
    use crate::file_state::{StateButton, StateSurface};
    let surface = match surface {
        StateSurface::Sidebar => 0,
        StateSurface::PageRemote => 1,
    };
    let button = match button {
        StateButton::Retry => 0,
        StateButton::Details => 1,
        StateButton::Copy => 2,
        StateButton::Cancel => 3,
    };
    surface * 8 + button
}

/// The **Files page**'s pane, as the tree's index.
pub(super) fn pane_side_index(side: crate::transfer_queue::PaneSide) -> usize {
    match side {
        crate::transfer_queue::PaneSide::Local => 0,
        crate::transfer_queue::PaneSide::Remote => 1,
    }
}

/// The **Files page**'s toolbar button, as the tree's index.
pub(super) fn files_page_tool_index(tool: crate::chrome::FilesPageTool) -> usize {
    crate::chrome::FILES_PAGE_TOOLS
        .iter()
        .position(|t| *t == tool)
        // *Compare* is on the command bar only: the index after the toolbar's.
        .unwrap_or(crate::chrome::FILES_PAGE_TOOLS.len())
}

/// The **Files page**'s queue button, as the tree's index.
pub(super) fn files_queue_button_index(key: &str) -> usize {
    crate::chrome::FILES_QUEUE_BUTTONS
        .iter()
        .position(|k| *k == key)
        .unwrap_or_default()
}
