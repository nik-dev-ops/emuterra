use super::*;

/// Which of the two lists an index came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChromeSource {
    Menu,
    Toolbar,
}

/// What clicking a menu item or a toolbar button **does**.
///
/// ## Why this is an enum and not a closure
///
/// Because the table has to be **inspectable**. A `HashMap<&str, Box<dyn Fn>>` would
/// be shorter and then nothing could ask "does every button have an action", which is
/// the whole point: nineteen buttons that are drawn and clicked and do nothing is
/// the defect this table exists to close.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChromeAction {
    /// Open or close the sidebar filter.
    ///
    /// One action behind **three** buttons (`Sessions` twice and `Servers`),
    /// because those three are the same thing: the browser of saved sessions is
    /// the tree, and the only part of it that was missing was a way to find
    /// something in it.
    ToggleFilter,
    /// Turn broadcast on, or off again — `terminal.broadcast_key`.
    ///
    /// **One action behind two doors** — the chord `terminal.broadcast_key`
    /// (`Ctrl+Shift+B` by default) and the status strip's own chip once it is
    /// drawn. Both call `TerminalApp::toggle_broadcast`, so they are one feature
    /// and not two operations that could drift.
    ///
    /// The toolbar's *MultiExec* no longer comes here.
    ToggleBroadcast,
    /// Open or close **MultiExec** — the toolbar's *MultiExec* button.
    ///
    /// One action and one function ([`crate::app::TerminalApp::toggle_multi_exec`]):
    /// the button, the mode and the restore path are one feature.
    ToggleMultiExec,
    /// Open the **tile view** with a preset, without MultiExec — the *View*
    /// menu's five rows.
    OpenTiles(crate::tile_view::TileLayout),
    /// Leave the grid and go back to the window it hid. The *View* menu's row
    /// and the tile bar's *Exit* button share it.
    ExitTiles,
    /// Close the active tab, and the window with it when it was the last one.
    CloseTab,
    /// Close every tab and page of this window; the window stays open.
    CloseAllTabs,
    /// Open a local shell in a new tab.
    NewLocalSession,
    /// Open a **new window** of this process with a fresh local shell (*Terminal → New
    /// window*).
    NewWindow,
    /// Collapse the sidebar, or bring it back.
    ///
    /// The variant exists anyway because the window's own gesture handling should name what it
    /// does — and a window that writes `ChromeAction::NotBuilt("…")` for a feature it has would
    /// be lying to its status strip.
    ToggleSidebar,
    /// The terminal's text one step bigger.
    ///
    /// The variant exists so the window's own gesture handling can **name** what it does — and a
    /// window that answered a zoom with `ChromeAction::NotBuilt("…")` would be lying to its status
    /// strip about a feature it has.
    ZoomIn,
    /// And one step smaller. Same reasoning as [`ChromeAction::ZoomIn`].
    ZoomOut,
    /// Back to `terminal.font_size`. Same reasoning as [`ChromeAction::ZoomIn`].
    ZoomReset,
    /// Throw away the scrollback of the active pane.
    ClearScrollback,
    /// Open the **AI agent activity** panel: the last 200 MCP tool calls of
    /// this window.
    ShowMcpActivity,
    /// Open the scrollback search over the grid.
    ///
    /// **Not bound to a menu item or a toolbar button**, and that is on purpose. Adding a second
    /// `View` row would need a submenu this window does not draw, and re-pointing `View` at the
    /// search would take the clear away. The variant exists so the window's own chord names what
    /// it does — and a window that answered "search the scrollback" with `NotBuilt("…")` would
    /// be lying to its status strip about a feature it has.
    FindInScrollback,
    /// Open the Help panel.
    ///
    /// **One action behind three buttons** — the menu's `Help` and the toolbar's, which
    /// are two labels for one thing, exactly as `ToggleFilter` is one behind three — and
    /// behind `F1` too, which is called out separately because a
    /// chord has no label to put in this table.
    ShowHelp,
    /// Restore the unfinished first-run guide on the Home tab.
    ShowOnboarding,
    /// Open the **About** category of the Settings page: the version, the files,
    /// the notices and the settings.
    ///
    /// **One action behind three doors** — the Help menu's *About* row, the
    /// toolbar's `Packages` button and the first-run step — and all three open the
    /// page's category.
    ShowAbout,
    /// Open the **updater's panel**: what the update server offers, and the
    /// question the install asks.
    ///
    /// The window's *Help → Check for updates…* row. The check runs on a
    /// **worker thread** — the window's thread draws, it does not wait for a
    /// server — and the **install always asks**: the panel that shows the
    /// offer is the panel that asks the question.
    CheckForUpdates,
    /// Open the **licences panel**: where the third-party notices are and what
    /// is in them.
    ///
    /// The window's *Help → Licences* row. The file is installed beside the
    /// program, and the panel says where it is on this machine.
    ShowLicences,
    /// Open the **Settings page**: every key of the schema, written to the file `emt
    /// config set` writes.
    ///
    /// **One action behind two buttons** — the menu's `Settings` and the toolbar's, which
    /// are two labels for one thing, exactly as `ToggleFilter` is one behind three and
    /// `ShowHelp` is one behind two. Both were [`NotBuilt`] with the reason *"the
    /// preferences dialog is not built; `emt config` does the same work from the
    /// shell"*, and that sentence was **true and still wrong**: the CLI does the same
    /// work, and so does this.
    ///
    /// It is a `ChromeAction` rather than a key-driven path for the reason
    /// [`ChromeAction::ShowHelp`] is one: the panel needs rows built from the schema, and
    /// the window is the only place that can hand them a `Settings`.
    ShowSettings,
    /// Toggle the Settings page's **transient** *Show technical names* view.
    ///
    /// The value is a **view**, not a setting: nothing is written to
    /// `settings.toml`, there is no schema key, and the next opening of the page
    /// puts it back to off. The `Settings` menu's row is the door, because the
    /// page's own clickable kinds are fixed and a page
    /// control that the mouse alone cannot reach would not be a control.
    ToggleTechnicalNames,
    /// Put the Settings page's focused row **schema key** on the clipboard.
    ///
    /// The key and not the label or the search hit's path: it is what a person
    /// pastes into `emt config get`.
    CopySettingsKey,
    /// Cut the active pane in two, side by side or stacked.
    ///
    /// **The only `ChromeAction` that carries a payload**, and the reason it can: the
    /// cut's axis is an argument to one operation rather than two operations.
    /// `CHROME_ACTIONS` is keyed by the label the window draws, so a second variant per
    /// axis would need a second label.
    ///
    /// It replaces `NotBuilt("no split panes yet — use the tab bar")`, which was a
    /// sentence that became false the moment `Ctrl+Shift+E` worked: a button that
    /// says "use the tab bar" while the window has split panes is the kind of "no
    /// visible result" this project keeps finding.
    ///
    /// A refused cut is **not** a failure here: `run_chrome_action` answers `false`
    /// and puts the reason in `self.note`, so the status strip names both numbers.
    SplitPane(crate::split::SplitAxis),
    /// Open the toolbar *Split* button's **menu**.
    ///
    /// *Single terminal mode*, *2 terminals mode (vertical split)*, *2 terminals mode
    /// (horizontal split)* and *4 terminals mode*. The button was a vertical split,
    /// which is one of the four and not the question the button asks.
    ///
    /// The menu is [`crate::context_menu::SPLIT_ITEMS`] on the shared context-menu
    /// surface, anchored under the button. The vertical split's **keyboard** path
    /// stays `terminal.split_vertical_key`; the button is only a door to the menu.
    OpenSplitMenu,
    /// Turn the focused pane into **four** panes.
    ///
    /// A chord that belonged to two features would be a chord nobody could
    /// rebind.
    SplitIntoFour,
    /// Bring the view back to the live bottom.
    ///
    /// The variant exists so the window's own gestures **name** what they do — and a window that
    /// answered "jump to the bottom" with `NotBuilt("…")` would be lying to its status strip about
    /// a feature it has.
    JumpToBottom,
    /// Stop the macro recording and write the macro: the Macros menu's
    /// *Stop recording* row, shown while a recording runs.
    StopMacro,
    /// Leave, the way the `Exit` button and `Ctrl+Q` do.
    Quit,
    /// Not built, and this is the **reason** to put in the status strip.
    ///
    /// A button that says why it does nothing is honest; a button that does nothing
    /// silently is the thing this project keeps finding. The reason is part of the
    /// value rather than left to the caller, so no caller can invent one and no caller
    /// can forget one.
    NotBuilt(&'static str),
    /// Open the command palette.
    ShowCommandPalette,
    /// Open again the tab closed last.
    ReopenClosedTab,
    /// Ask for the name of the macro to **record**.
    ///
    /// The window's *Macros → Record a macro…* row and the panel's own
    /// *Record* button are the **same** action, so a person who reaches the
    /// recorder either way is asked the same question.
    RecordMacro,
    /// Open the **host manager**: every configured host and every bookmark,
    /// with a filter and an *imported* column.
    ///
    /// **One action behind two doors** — the menu's *Manage hosts…* and the
    /// toolbar's *Servers* — is **not** the case here: the toolbar's `Servers`
    /// opens the **filter**, which is a different thing. The manager is its
    /// own action, and the variant exists so the menu bar's row carries it
    /// rather than a label the window has to look up.
    ManageHosts,
    /// Open the **import checklist**: the config's hosts that are not imported
    /// yet, with a filter and "select all in group".
    ImportHosts,
    /// Open the **Connect dialog**: the Quick-connect field's long form — a
    /// host, a port, a user, an auth mode and a "save as bookmark" switch.
    ///
    /// **One action behind one door** — the menu's *New session…* — because
    /// there is no toolbar button for it and none should be invented: a button
    /// on the toolbar would put a form in the middle of the buttons that open
    /// panels, and the form is a thing a person fills in, not a thing they
    /// press once.
    NewSession,
    /// Open the step that asks **where** the hosts come from: PuTTY, RDM,
    /// SecureCRT or a CSV file.
    ///
    /// Its own action, and not a payload of [`ChromeAction::ImportHosts`],
    /// because the two open **different** panels: the checklist of the ssh
    /// config's hosts, and the step that says which file to read.
    ImportFromOther,
    /// Open the **Export sessions** panel: the format, the file, the scope,
    /// *Include passwords* (off) and — for a plain-text format — the second
    /// confirmation.
    ///
    /// Its own action, and not a payload of another one, because it opens
    /// **another** panel: the export is the way **out**, and the import
    /// checklist is the way **in**.
    ExportSessions,
    /// Open the **key-generation dialog**: the kind of key, the comment,
    /// the passphrase (typed twice) and the file.
    GenerateKey,
    /// Open the **SSH config diagnostics** panel: every problem the parser
    /// found in the config and in the files it includes, one row each —
    /// `file:line` and the sentence.
    ///
    /// Its own action, and not a payload of another one, because it opens
    /// **another** panel: the panel lists the problems of a file, and the
    /// command that lists the same problems is `emt validate` — the
    /// **same collection**, so the window and the command cannot disagree
    /// about what is wrong.
    ShowDiagnostics,
    /// Open the **keybindings panel**: every rebindable action with the
    /// sequence in force, its context and where the sequence came from — and
    /// the *Record* and *Reset* buttons.
    ///
    /// Its own action, and not a payload of another one, because it opens
    /// **another** panel: the panel lists the actions of
    /// `emuterra_session::keybinds::KEYBINDINGS`, and the command that lists
    /// the same actions is `emt keybinds list` — the **same table**, so
    /// the window and the command cannot disagree about what is rebindable.
    ShowKeybindings,
    /// Open the **command list** panel: the commands of the active pane,
    /// newest first — the command's text, the status it finished with (or
    /// *running*), and how many lines ago its prompt was.
    ///
    /// Its own action, and not a payload of another one, because it opens
    /// **another** panel: the commands belong to a **live pane**, and the
    /// panel is the only place a pane's commands can be read.
    ShowCommands,
    /// Open the **shell-integration** panel: the status of every shell, the
    /// snippet a person puts on a **remote** host, and the diff of the
    /// change that *Install* or *Uninstall* would make.
    ///
    /// Its own action, and not a payload of another one, because it opens
    /// **another** panel: the panel is the window's half of
    /// `emt shell-integration`, and it writes the rc file through the
    /// **same** functions in `emuterra-session` the command does.
    ShowShellIntegration,
    /// Open the menu bar's drop-down.
    ///
    /// **The only variant with no payload of its own**, because the label the menu
    /// is named by is the very thing the caller asked about — the hit that was
    /// clicked. Every menu-bar label maps here, and the drop-down's **rows** carry
    /// the real actions (see [`crate::menu_bar::MENUS`]).
    ///
    /// It is a `ChromeAction` rather than a special case in the click handler for
    /// the reason the whole table is one: "what does this button do" has to be
    /// answerable by looking in **one** place, and a label that opens a menu is an
    /// answer like any other.
    OpenMenu,
    /// Open the **Files tab**: the local pane, the remote pane and the transfer
    /// queue.
    ///
    /// Its own action, and not a payload of another one, because it opens
    /// **another** panel: the browser's own tab — the thing the SFTP side tab
    /// shows for one session, and this shows for the window, with the queue
    /// beside it.
    OpenFilesTab,
    /// Open the **parallel dialog**: the hosts a command runs on, the
    /// command, and the three views of what the run said.
    ///
    /// Its own action, and not a payload of another one, because it opens
    /// **another** panel: *Tools → Run on many hosts…* is a feature of its
    /// own, and the chord `ui.parallel_key` opens the **same** panel through
    /// the same function.
    OpenParallel,
    /// Open the **tunnels panel**: the *Tools* side tab, with the tunnels of
    /// this window and the form that makes one.
    ///
    /// Its own action, and not a payload of another one, because it opens
    /// **another** panel: *Tools → Port forwarding…* is a feature of its own,
    /// and the chord `ui.tunnels_key` opens the **same** panel through the
    /// same function.
    OpenTunnels,
    /// Show the saved macro library in the sidebar.
    OpenMacrosPanel,
}

/// Which **group** of the toolbar a button belongs to.
///
/// ## Why this is a column of the action table and not a list of its own
///
/// The toolbar draws a 1 px rule where one group ends and the next begins, and the
/// rule is placed from the two buttons that meet there — so "which group" is a fact
/// about the button, exactly like "what it does". A second list of labels would be a
/// copy of this table and the first thing to drift, and a `match` in the painter would
/// be a third spelling of the same list.
///
/// Three groups, and each is the toolbar's own sentence:
///
/// * [`Self::Connect`] — start a session, and pick the host it goes to.
/// * [`Self::Workspace`] — the panels and the arrangement: the tools, the session list,
///   the two menus that change the view, the split and the multi-exec grid.
/// * [`Self::Application`] — the entries about the program itself: its versions, its
///   settings, its help and the way out.
///
/// A group's members are the **contiguous run** of buttons that carry it. That is not
/// enforced by the type and does not need to be: what the painter draws is the seam
/// between two different groups that are next to each other, so a label written twice
/// in the order would get a rule on each side of its run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarGroup {
    Connect,
    Workspace,
    Application,
}

/// What a row of the **tunnels panel** does.
///
/// ## Why an enum and not a bool
///
/// Because the two actions are two **different** things and a bool would say
/// "the other one" — a row whose button is `false` is a row that stops, and a
/// row whose button is `true` is a row that starts, and the reader of the hit
/// map has to work out which is which. The enum names them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TunnelAction {
    /// Start the tunnel.
    Start,
    /// Stop the tunnel.
    Stop,
}
impl TunnelAction {
    /// What the button **says**.
    ///
    /// The words are the panel's own and not a catalogue key: they are chrome
    /// text — the sidebar's labels — and the modal layer's catalogue does not
    /// reach them yet.
    pub fn label(self) -> &'static str {
        match self {
            TunnelAction::Start => "Start",
            TunnelAction::Stop => "Stop",
        }
    }

    /// The action a tunnel in this state offers.
    ///
    /// A tunnel that is **up** — or on its way up — can be stopped, and every
    /// other state can be started. The two are one button and not two: a row
    /// with a *Stop* button and a row with a *Start* button are the same
    /// control in two states, and the state says which.
    pub fn for_state(state: emuterra_tunnels::TunnelState) -> Self {
        match state {
            emuterra_tunnels::TunnelState::Running | emuterra_tunnels::TunnelState::Starting => {
                TunnelAction::Stop
            }
            _ => TunnelAction::Start,
        }
    }
}

/// What the **macros panel** does.
///
/// ## Why the four are **one row** and not one button per macro
///
/// Because the sidebar is narrow and a macro's name is the thing a person
/// looks for: a row per macro with four buttons beside it would leave the
/// name a few characters wide. So the panel has **one row of actions** — *Record*,
/// *Stop*, *Play*, *Delete* — and the **selected** macro is what three of
/// them work on. The fourth, *Record*, works on no macro at all: it makes one.
///
/// ## Why an enum and not four booleans
///
/// Because the four are four **different** things, and a bool would say "the
/// other one". The reader of the hit map has to know which is which without
/// guessing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MacroAction {
    /// Start recording a new macro.
    Record,
    /// Stop the recording that is running.
    Stop,
    /// Play the selected macro into the focused pane.
    Play,
    /// Remove the selected macro.
    Delete,
}
impl MacroAction {
    /// The four actions, in the order they are drawn.
    pub const ALL: [MacroAction; 4] = [
        MacroAction::Record,
        MacroAction::Stop,
        MacroAction::Play,
        MacroAction::Delete,
    ];

    /// What the button **says**.
    ///
    /// The words are the **catalogue's**: the panel is a part of the window and
    /// a Serbian window says *Snimi* where the English one says *Record*.
    ///
    /// The **key** is the catalogue's and the **word** is what it holds, so the
    /// identity of the button and the word a person reads are two separate
    /// facts — the same split the toolbar's own keys have.
    pub fn label(self) -> String {
        match self {
            MacroAction::Record => emuterra_session::tr!("macro-panel.record"),
            MacroAction::Stop => emuterra_session::tr!("macro-panel.stop"),
            MacroAction::Play => emuterra_session::tr!("macro-panel.play"),
            MacroAction::Delete => emuterra_session::tr!("macro-panel.delete"),
        }
    }

    /// Whether the action **can be pressed** right now.
    ///
    /// ## Why *Play* cannot be pressed while a **recording** runs
    ///
    /// Because a playback typed into the pane the recorder is watching is a
    /// recording that holds **its own playback**, and a person who pressed *Play*
    /// would get a macro that runs and a recording that keeps it (QA5C). The *Stop*
    /// button is the door that has to be opened first, and the button says so by
    /// being **drawn disabled**.
    ///
    /// ## Why it is **one function**
    ///
    /// Because the painter and the click handler have to answer the same
    /// question: a button that is drawn disabled and a button that is pressed
    /// are two answers, and a panel that draws one and does the other is the
    /// "it highlighted and then did nothing" defect the disabled look exists
    /// to remove.
    ///
    /// ## The other two states the buttons name
    ///
    /// The function used to answer for *Play* alone and say "pressable" for the
    /// rest, while the window's own handlers already refused the others with a
    /// status note. That is the same two answers in a new place: a *Stop* that is
    /// drawn live while nothing is recording, and a *Play* or *Delete* drawn live
    /// over a list with nothing chosen, are buttons that promise a thing the panel
    /// then says it cannot do. The rule is the handler's own, in one place:
    ///
    /// * *Record* and *Stop* are **one control in two states** — a recording is one
    ///   at a time, so *Record* is the door while none runs and *Stop* is the door
    ///   while one does;
    /// * *Play* and *Delete* act on the **selected** macro, and a panel with
    ///   nothing chosen has nothing to act on.
    pub fn enabled(self, view: &MacroPaneView) -> bool {
        match self {
            MacroAction::Record => !view.recording,
            MacroAction::Stop => view.recording,
            MacroAction::Play => view.selected.is_some() && !view.recording,
            MacroAction::Delete => view.selected.is_some(),
        }
    }
}
