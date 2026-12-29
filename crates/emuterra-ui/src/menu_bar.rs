//! The menu bar's **drop-downs**.
//!
//! ## What this file is
//!
//! The menu bar's seven labels (`Terminal`, `Sessions`, `View`, `Tools`, `Settings`,
//! `Macros`, `Help`) are **menus**, and each one opens a panel of rows. This file is
//! the table of what those panels hold, and it is a table rather than code in the
//! painter for the reason `chrome::CHROME_ACTIONS` is one: nineteen buttons that are
//! drawn and do nothing is the defect this repository keeps finding, and a list of
//! rows a test can ask about is the only thing that closes it.
//!
//! ## Why the menu bar and the toolbar have **two** tables
//!
//! Five labels are on **both** — `Sessions`, `View`, `Tools`, `Settings`, `Help` —
//! and they are **different controls**. The menu bar's `View` opens a menu and the
//! toolbar's `View` opens the **same** menu. One table keyed by the label cannot
//! hold both, so `chrome::CHROME_ACTIONS` was split into `MENU_ACTIONS` (what a
//! menu-bar label does: open its drop-down) and `TOOLBAR_ACTIONS` (what a toolbar
//! button does), and this file holds the drop-down's **rows**.
//!
//! ## The row's height is the vocabulary's, and not this file's
//!
//! This file says what a drop-down **holds**; it does not say how tall a row is.
//! The bar's rows and the context menu's are drawn by one shared panel at
//! `MenuMetrics::for_chrome`'s row, which is `widgets::menu_row_height` — the
//! drop-down's row (the line plus the density's padding on one side, the panel's
//! own padding supplying the other) and not the content row a panel draws. The
//! menu's own three numbers are its panel's padding, its hint column's gap and
//! its rule's height; none of them is a row.
//!
//! ## A row that is not built is drawn **disabled**, with its phase
//!
//! `ChromeAction::NotBuilt(reason)` is the whole of it: the reason is **in the
//! action**, so a row cannot be drawn disabled for one reason and act for another,
//! and the reason is printed in the row's right-hand column — the same column the
//! chord goes in — so a person can read *when* it arrives without clicking it.
//!
//! ## The chord beside a row is **this person's** chord
//!
//! [`Chord`] names a **binding** rather than a string, and the string is resolved
//! from the window's own [`crate::app::Bindings`] when the panel is opened.

use crate::chrome::ChromeAction;

/// Which binding a row prints beside it.
///
/// A **binding** and not a string, for the reason the module's own header gives: the
/// chord a row shows is the one the person's `settings.toml` says, and a literal
/// here would be a second copy of a default that `defaults.rs` already owns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chord {
    /// `ui.sidebar_toggle_key` — the chord that collapses the sidebar and brings it
    /// back.
    SidebarToggle,
    /// `terminal.close_tab_key`.
    CloseTab,
    /// `ui.session_browser_key` — the session browser's filter.
    SessionBrowser,
    /// `ui.help_key`.
    Help,
    /// `ui.parallel_key` — the parallel dialog's chord.
    Parallel,
    /// `ui.tunnels_key` — the tunnels panel's chord.
    Tunnels,
    /// `terminal.new_window_key` — the new window's chord.
    NewWindow,
    /// `terminal.new_tab_key`.
    NewTab,
    /// `terminal.quit_key`.
    Quit,
    /// `terminal.split_vertical_key`.
    SplitVertical,
    /// `terminal.split_horizontal_key`.
    SplitHorizontal,
    /// `terminal.clear_scrollback_key`.
    ClearScrollback,
    /// `ui.command_palette_key`.
    CommandPalette,
    /// `ui.search_key` — the scrollback search.
    Find,
    /// `terminal.broadcast_key`.
    Broadcast,
}

impl Chord {
    /// The chord, spelled the way the window prints it.
    ///
    /// `Ctrl+Shift+J` and not `ctrl+shift+j`, because a **panel** is not a settings
    /// file: the plan writes its own table as `Ctrl+Shift+F`, and a table of rows
    /// read in lower case reads as a typo.
    pub fn text(self, bindings: &crate::app::Bindings) -> String {
        use crate::app::Binding;
        let binding = match self {
            Chord::SidebarToggle => bindings.sidebar_toggle,
            Chord::CloseTab => bindings.close_tab,
            Chord::SessionBrowser => bindings.filter,
            Chord::Help => bindings.help,
            Chord::Parallel => bindings.parallel,
            Chord::Tunnels => bindings.tunnels,
            Chord::NewWindow => bindings.new_window,
            Chord::NewTab => bindings.new_tab,
            Chord::Quit => bindings.quit,
            Chord::SplitVertical => bindings.split_vertical,
            Chord::SplitHorizontal => bindings.split_horizontal,
            Chord::ClearScrollback => bindings.clear_scrollback,
            Chord::CommandPalette => bindings.command_palette,
            Chord::Find => bindings.find,
            Chord::Broadcast => bindings.broadcast,
        };
        Binding::display(&binding)
    }
}

/// One row of a drop-down, as the **table** holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuBarEntry {
    /// The **catalogue key** of what the row says.
    ///
    /// The table is `const`, so it cannot call `tr!`: the macro reads the global
    /// translator, and a `const` runs before there is one. The table therefore
    /// holds the key — the row's **durable name** — and [`OpenMenu::open`] reads
    /// the sentence out of the catalogue (`menu-terminal.new-local-terminal` in
    /// `assets/i18n/en.ftl` and in every other catalogue). The English text has
    /// one home and not two: the English catalogue.
    pub label_key: &'static str,
    /// The binding whose chord is printed beside it, if any.
    pub chord: Option<Chord>,
    /// What choosing the row does.
    pub action: ChromeAction,
    /// Whether a **group separator** stands above this row.
    ///
    /// Row-model data: the table below already has groups — the window's own
    /// panels, the tree's proposals, the tile presets — and the separator is where
    /// the group changes. The painter draws the rule the layout puts there, and
    /// the hit map reads the same row.
    ///
    /// This is the **authored** boundary. The rows the window draws come from
    /// [`OpenMenu::open`], which applies the merge rule:
    /// `context_menu::rule_is_kept` drops a rule whose group above holds **one**
    /// row, and the painter and the hit map read the built rows, so neither can
    /// see a rule the other does not.
    pub separator_before: bool,
    /// The letter this row answers to **while its menu is open** when the
    /// catalogue value does not mark one, or `None` when it has none.
    ///
    /// **A field and not a rule**, for the reason [`Menu::mnemonic`] gives. The
    /// **drawn** letter is the catalogue's `&`-marker when the value marks one
    /// ([`emuterra_session::i18n::split_marker`]) and this field otherwise — the
    /// English fallback, because the English catalogue need not mark. The letter
    /// here is the first letter of the **English** label that no earlier row of
    /// the same menu has taken; one letter has to serve a language that does not
    /// mark. `Alt`+letter opens a **menu**; a **bare** letter reaches a **row of
    /// the open menu**, and the two gestures never compete.
    pub mnemonic: Option<char>,
}

impl MenuBarEntry {
    /// A row with no chord.
    const fn plain(label_key: &'static str, action: ChromeAction) -> MenuBarEntry {
        MenuBarEntry {
            label_key,
            chord: None,
            action,
            separator_before: false,
            mnemonic: None,
        }
    }

    /// A row that prints a chord.
    const fn keyed(label_key: &'static str, chord: Chord, action: ChromeAction) -> MenuBarEntry {
        MenuBarEntry {
            label_key,
            chord: Some(chord),
            action,
            separator_before: false,
            mnemonic: None,
        }
    }

    /// The same row, with a **group separator** above it.
    ///
    /// This is where a group is **authored**. Whether the rule is drawn is the
    /// merge rule's answer, applied by [`OpenMenu::open`]: a rule whose group
    /// above holds one row is not a boundary.
    const fn after_rule(self) -> MenuBarEntry {
        MenuBarEntry {
            label_key: self.label_key,
            chord: self.chord,
            action: self.action,
            separator_before: true,
            mnemonic: self.mnemonic,
        }
    }

    /// The same row, answering to `letter` while the menu is open.
    const fn with_mnemonic(self, letter: char) -> MenuBarEntry {
        MenuBarEntry {
            label_key: self.label_key,
            chord: self.chord,
            action: self.action,
            separator_before: self.separator_before,
            mnemonic: Some(letter),
        }
    }

    /// The reason the row is drawn **disabled**, if it is.
    ///
    /// `ChromeAction::NotBuilt(reason)` is the only answer, and the reason is
    /// **in** the action — so a row cannot be drawn disabled for one reason and act
    /// for another.
    pub fn disabled_reason(&self) -> Option<&'static str> {
        match self.action {
            ChromeAction::NotBuilt(why) => Some(why),
            _ => None,
        }
    }

    /// Whether the row carries a **marker column** — a tick beside a toggle.
    ///
    /// The **capacity** and not the state: the panel has to reserve the column
    /// whether or not the toggle is on, or a menu whose first tick appears would
    /// push every label to the right.
    pub fn has_marker(&self) -> bool {
        matches!(self.action, ChromeAction::ToggleSidebar)
    }
}

/// What the window tells the menu bar about itself.
///
/// The rows are constants; **whether a toggle is on** is not, and a table that
/// cannot say "this one is on" draws every toggle the same way.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MenuBarState {
    /// Whether the sidebar is on screen.
    pub sidebar_visible: bool,
    /// Whether a macro recording is running: the Macros menu then offers *Stop
    /// recording*.
    pub recording: bool,
}

/// The `Terminal` menu.
///
/// Three rows, and all are the window's own features: a **new local terminal**,
/// the **command list** and **close the tab**. The tab strip's `+` and the
/// tab's cross are the same two operations under other names — the menu is a
/// third door onto them, not a different feature.
///
/// **Commands…** is the pane's own `OSC 133` marks: the commands this pane ran,
/// newest first. The parity table says so, in the same commit.
///
/// **Shell integration…** is the panel of the **shell integration**: the status
/// of every shell, the snippet a person puts on a **remote** host, and the diff
/// of the change that *Install* or *Uninstall* would make. Its half in the
/// command line is `emt shell-integration`, and the parity table says so.
const TERMINAL: &[MenuBarEntry] = &[
    MenuBarEntry::keyed(
        "menu-terminal.new-local-terminal",
        Chord::NewTab,
        ChromeAction::NewLocalSession,
    )
    .with_mnemonic('N'),
    // A second window of the process, with its own shell.
    MenuBarEntry::keyed(
        "menu-terminal.new-window",
        Chord::NewWindow,
        ChromeAction::NewWindow,
    )
    .with_mnemonic('e'),
    // The two panels that read the pane the person is looking at.
    MenuBarEntry::plain("menu-terminal.commands", ChromeAction::ShowCommands)
        .after_rule()
        .with_mnemonic('C'),
    MenuBarEntry::plain(
        "menu-terminal.shell-integration",
        ChromeAction::ShowShellIntegration,
    )
    .with_mnemonic('S'),
    MenuBarEntry::keyed(
        "menu-terminal.close-tab",
        Chord::CloseTab,
        ChromeAction::CloseTab,
    )
    .after_rule()
    .with_mnemonic('l'),
    MenuBarEntry::plain("menu-terminal.close-all-tabs", ChromeAction::CloseAllTabs)
        .with_mnemonic('o'),
    MenuBarEntry::keyed("menu-terminal.exit", Chord::Quit, ChromeAction::Quit)
        .after_rule()
        .with_mnemonic('x'),
];

/// The `Sessions` menu.
///
/// The two windows the **host manager** brings are here, and they are
/// **built**: *Manage hosts…* lists every configured host and every bookmark,
/// and *Import from SSH config…* is the checklist of the hosts that are not
/// imported yet.
/// imported yet.
///
/// *New session…* is the **Connect dialog** — the Quick-connect field's long
/// form. It is the **first** row because it is the one a person reaches for
/// when the tree does not hold what they want: a host that is not in
/// `~/.ssh/config`, a port that is not the one the config says, or a host they
/// have not saved yet.
const SESSIONS: &[MenuBarEntry] = &[
    MenuBarEntry::plain("menu-sessions.new-session", ChromeAction::NewSession).with_mnemonic('N'),
    // The three ways the sidebar's hosts are shaped: manage, import twice.
    MenuBarEntry::plain("menu-sessions.manage-hosts", ChromeAction::ManageHosts)
        .after_rule()
        .with_mnemonic('M'),
    MenuBarEntry::plain(
        "menu-sessions.import-from-ssh-config",
        ChromeAction::ImportHosts,
    )
    .with_mnemonic('I'),
    MenuBarEntry::plain(
        "menu-sessions.import-from-another-program",
        ChromeAction::ImportFromOther,
    )
    .with_mnemonic('p'),
    MenuBarEntry::keyed(
        "menu-sessions.session-browser",
        Chord::SessionBrowser,
        ChromeAction::ToggleFilter,
    )
    .after_rule()
    .with_mnemonic('S'),
    MenuBarEntry::plain(
        "menu-sessions.export-sessions",
        ChromeAction::ExportSessions,
    )
    .after_rule()
    .with_mnemonic('E'),
    // The **Files tab**: the local pane, the remote pane and the transfer queue
    // — the window's own browser, over both sides.
    MenuBarEntry::plain("menu-sessions.files", ChromeAction::OpenFilesTab)
        .after_rule()
        .with_mnemonic('F'),
];

/// The `View` menu.
///
/// **Show sidebar** is the row that matters here: it is **checked** while the
/// sidebar is on screen, and it collapses and restores through the **same**
/// [`crate::splitter::toggle_collapse`] the double click on the edge uses, so the
/// two cannot disagree about what "collapsed" means.
const VIEW: &[MenuBarEntry] = &[
    MenuBarEntry::keyed(
        "menu-view.show-sidebar",
        Chord::SidebarToggle,
        ChromeAction::ToggleSidebar,
    )
    .with_mnemonic('S'),
    MenuBarEntry::keyed(
        "menu-view.clear-scrollback-and-screen",
        Chord::ClearScrollback,
        ChromeAction::ClearScrollback,
    )
    .with_mnemonic('C'),
    // **The two cuts**, added: the toolbar's *View* now opens this menu, and a
    // person who clicked it expecting the screen to split must find the cuts
    // here (the *Split* button's own menu is the other door). The same
    // `SplitPane` action the context menu and the two split keys use
    // (`terminal.split_vertical_key`, `terminal.split_horizontal_key`).
    MenuBarEntry::keyed(
        "menu-view.split-vertically",
        Chord::SplitVertical,
        ChromeAction::SplitPane(crate::split::SplitAxis::Vertical),
    )
    .with_mnemonic('p'),
    MenuBarEntry::keyed(
        "menu-view.split-horizontally",
        Chord::SplitHorizontal,
        ChromeAction::SplitPane(crate::split::SplitAxis::Horizontal),
    )
    .with_mnemonic('l'),
    MenuBarEntry::plain("menu-view.split-into-four", ChromeAction::SplitIntoFour)
        .after_rule()
        .with_mnemonic('i'),
    // The preset is a **capacity**: more tabs than slots are paged with the grid's own
    // arrows and wheel.
    MenuBarEntry::plain(
        "menu-view.tile-tabs-2-columns",
        ChromeAction::OpenTiles(crate::tile_view::TileLayout::TwoColumns),
    )
    .after_rule()
    .with_mnemonic('T'),
    MenuBarEntry::plain(
        "menu-view.tile-tabs-2-rows",
        ChromeAction::OpenTiles(crate::tile_view::TileLayout::TwoRows),
    )
    .with_mnemonic('e'),
    MenuBarEntry::plain(
        "menu-view.tile-tabs-2x2",
        ChromeAction::OpenTiles(crate::tile_view::TileLayout::Quad),
    )
    .with_mnemonic('a'),
    MenuBarEntry::plain(
        "menu-view.tile-tabs-3x3",
        ChromeAction::OpenTiles(crate::tile_view::TileLayout::Nine),
    )
    .with_mnemonic('b'),
    // The last square preset shares every letter its English label holds with a
    // row above (`T`, `i`, `l`, `e`, `t`, `a`, `b`, `S`), so it has none: a
    // letter that did nothing would be worse than no letter.
    MenuBarEntry::plain(
        "menu-view.tile-tabs-4x4",
        ChromeAction::OpenTiles(crate::tile_view::TileLayout::Sixteen),
    ),
    // The **mode** itself, and the way back. *Multi-execution mode* is the same
    // action the toolbar's *MultiExec* button carries, so the button has a
    // keyboard path through the menu bar — its own chord is the tile bar's
    // *Exit*, and the mode is not what `Ctrl+Shift+B` toggles.
    MenuBarEntry::plain(
        "menu-view.multi-execution-mode",
        ChromeAction::ToggleMultiExec,
    )
    .after_rule()
    .with_mnemonic('M'),
    MenuBarEntry::plain("menu-view.single-view", ChromeAction::ExitTiles).with_mnemonic('n'),
    MenuBarEntry::plain("menu-view.ai-agent-activity", ChromeAction::ShowMcpActivity)
        .with_mnemonic('g'),
];

/// The `Tools` menu.
///
/// *Generate a key…* is built: the window's key-generation dialog. **SSH config
/// diagnostics…** is **built**: it lists every problem the parser found in the ssh
/// config and in the files it includes.
///
/// *Run on many hosts…* is **built**: the parallel dialog — the hosts, the command and
/// the three views of the run. The chord beside it is `ui.parallel_key`, and it opens
/// the **same** panel the key opens.
///
/// *Port forwarding…* is the **tunnels panel**: it opens the *Tools* side tab, where
/// the tunnels of this window are listed and where a new one is made.
const TOOLS: &[MenuBarEntry] = &[
    MenuBarEntry::plain("menu-tools.generate-a-key", ChromeAction::GenerateKey).with_mnemonic('G'),
    MenuBarEntry::plain(
        "menu-tools.ssh-config-diagnostics",
        ChromeAction::ShowDiagnostics,
    )
    .with_mnemonic('S'),
    // *Port forwarding…* is **built** — it opens the *Tools* side tab, where
    // the tunnels of this window are listed and where a new one is made. The
    // chord it prints beside it is this person's (`ui.tunnels_key`), and it is
    // the **same** chord the key path answers.
    MenuBarEntry::keyed(
        "menu-tools.port-forwarding",
        Chord::Tunnels,
        ChromeAction::OpenTunnels,
    )
    .after_rule()
    .with_mnemonic('T'),
    MenuBarEntry::keyed(
        "menu-tools.run-on-many-hosts",
        Chord::Parallel,
        ChromeAction::OpenParallel,
    )
    .with_mnemonic('R'),
    MenuBarEntry::keyed(
        "menu-tools.command-palette",
        Chord::CommandPalette,
        ChromeAction::ShowCommandPalette,
    )
    .with_mnemonic('C'),
];

/// The `Settings` menu.
///
/// The **Settings page** — the same page the toolbar's `Settings` button opens,
/// through the same [`ChromeAction::ShowSettings`], so the two cannot become two
/// different pages — the **keybindings panel**, which is a panel of its own and
/// not a section of the page, and the two **view actions** the page has no click
/// of its own for: the transient *Show technical names* and *Copy key*.
const SETTINGS: &[MenuBarEntry] = &[
    MenuBarEntry::plain("menu-settings.preferences", ChromeAction::ShowSettings).with_mnemonic('P'),
    MenuBarEntry::plain("menu-settings.keybindings", ChromeAction::ShowKeybindings)
        .with_mnemonic('K'),
    MenuBarEntry::plain(
        "menu-settings.technical-names",
        ChromeAction::ToggleTechnicalNames,
    )
    .with_mnemonic('S'),
    MenuBarEntry::plain("menu-settings.copy-key", ChromeAction::CopySettingsKey).with_mnemonic('C'),
];

/// The `Macros` menu.
///
/// *Record a macro…* is **built**: it asks for the name of the macro and
/// records what the terminal would have received, with the recorder's secret
/// guard — a panel's bytes are never recorded and the recording pauses at a
/// row that looks like a password prompt.
///
/// It is the **same** action as the *Macros* side tab's own *Record* button,
/// so a person who reaches the recorder either way is asked the same thing.
const MACROS: &[MenuBarEntry] = &[
    MenuBarEntry::plain("menu-macros.record-a-macro", ChromeAction::RecordMacro).with_mnemonic('R'),
    MenuBarEntry::plain("menu-macros.open-library", ChromeAction::OpenMacrosPanel)
        .with_mnemonic('M'),
    // Offered only while a recording runs ([`OpenMenu::open`] drops it otherwise).
    MenuBarEntry::plain("menu-macros.stop-recording", ChromeAction::StopMacro).with_mnemonic('S'),
];

/// The `Help` menu.
///
/// The help panel and the About panel — the two things a person opens when they
/// want to know what the program is or what it can do.
const HELP: &[MenuBarEntry] = &[
    MenuBarEntry::keyed("menu-help.help", Chord::Help, ChromeAction::ShowHelp).with_mnemonic('H'),
    MenuBarEntry::plain("menu-help.first-run", ChromeAction::ShowOnboarding).with_mnemonic('G'),
    MenuBarEntry::plain("menu-help.about", ChromeAction::ShowAbout).with_mnemonic('A'),
    // The **updater**: what the update server offers, and the question the
    // install asks. The check runs on a worker thread — the window's thread
    // draws, it does not wait for a server.
    MenuBarEntry::plain("menu-help.check-for-updates", ChromeAction::CheckForUpdates)
        .after_rule()
        .with_mnemonic('C'),
    // The **third-party notices**: the file that is installed beside the
    // program, and what is in it.
    MenuBarEntry::plain("menu-help.licences", ChromeAction::ShowLicences).with_mnemonic('L'),
];

/// One menu of the bar and the rows it holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Menu {
    /// The catalogue key of the title the bar draws.
    ///
    /// The catalogue already has the seven (`menu-terminal` … `menu-help`); the
    /// bar draws them through [`titles`], and the **English** label below stays
    /// the bar's identity — the hit map, `chrome::MENU_ACTIONS` and [`menu`] all
    /// name a menu by it.
    pub key: &'static str,
    /// The menu's English label — the bar's own **identity**, not the text it
    /// draws (that is [`titles`]).
    pub label: &'static str,
    /// The letter the bar answers to while `Alt` is held when the catalogue value
    /// does not **mark** one.
    ///
    /// **The English fallback**: the drawn letter is the catalogue's `&`-marker
    /// when the value marks one, so each language chooses its own; this field is
    /// what an unmarked value (the English catalogue) answers to. **A field and
    /// not a rule**, because the bar's letters are not all the label's first:
    /// `Tools` answers to `o` and `Settings` to `e`, since `Terminal` and
    /// `Sessions` already carry `T` and `S`. A rule computed from the label would
    /// give two menus the same letter the day either line above was reordered.
    pub mnemonic: char,
    /// The rows, in order.
    pub entries: &'static [MenuBarEntry],
}

/// The seven menus, in [`crate::chrome::MENU_ITEMS`]' order.
///
/// **One list**, and the order is the bar's: `chrome::MENU_ITEMS` says which labels
/// are drawn and this says what each of them holds, and a test asserts that the two
/// agree — a menu bar with a label that opens somebody else's menu is a window that
/// answers a question nobody asked.
pub const MENUS: [Menu; 7] = [
    Menu {
        key: "menu-terminal",
        label: "Terminal",
        mnemonic: 'T',
        entries: TERMINAL,
    },
    Menu {
        key: "menu-sessions",
        label: "Sessions",
        mnemonic: 'S',
        entries: SESSIONS,
    },
    Menu {
        key: "menu-view",
        label: "View",
        mnemonic: 'V',
        entries: VIEW,
    },
    Menu {
        key: "menu-tools",
        label: "Tools",
        mnemonic: 'o',
        entries: TOOLS,
    },
    Menu {
        key: "menu-settings",
        label: "Settings",
        mnemonic: 'e',
        entries: SETTINGS,
    },
    Menu {
        key: "menu-macros",
        label: "Macros",
        mnemonic: 'M',
        entries: MACROS,
    },
    Menu {
        key: "menu-help",
        label: "Help",
        mnemonic: 'H',
        entries: HELP,
    },
];

/// The seven titles the bar draws, in the **catalogue's** language, with the
/// letter each value **marks**.
///
/// The bar's titles are the catalogue's `menu-…` keys and not the English
/// identities in [`MENUS`]: a person whose language is Serbian reads *Prikaz*
/// over *View*'s drop-down. The window's [`crate::chrome::ChromeState::menu`] is
/// built from [`titles`], and the painter still answers `Hit::MenuItem(i)` with
/// the same `i`, so the identity and the drawn text stay two separate facts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarTitle {
    /// The text the bar draws, with the mnemonic marker removed.
    pub text: String,
    /// The letter `Alt` reaches: the catalogue's **marked** letter when the
    /// value marks one, and the table's [`Menu::mnemonic`] otherwise (the English
    /// fallback — the English catalogue need not mark).
    pub mnemonic: char,
    /// **Where** `mnemonic` stands in `text`, as a byte offset.
    ///
    /// The catalogue's marker carries the position, so a marked letter that also
    /// occurs earlier in the title is underlined where the marker put it. When
    /// the table's letter is the fallback there is no marker, and the first
    /// occurrence is the glyph — the rule the table's letters were chosen by.
    pub mnemonic_byte: Option<usize>,
}

/// The title and mnemonic of the menu at `index` in the bar, or `None` when the
/// bar has no such menu.
///
/// **One home for the split**: [`emuterra_session::i18n::split_marker`] is the
/// only place the `&` is understood, and this is the only place a bar title is
/// resolved.
pub fn title(index: usize) -> Option<BarTitle> {
    let menu = MENUS.get(index)?;
    let marked = emuterra_session::i18n::split_marker(&emuterra_session::tr!(menu.key));
    let mnemonic = marked.letter.unwrap_or(menu.mnemonic);
    // The catalogue's marker carries the position; the table's letter is the
    // fallback and has none, so its first occurrence is the glyph.
    let mnemonic_byte = marked.letter_byte.or_else(|| marked.text.find(mnemonic));
    Some(BarTitle {
        text: marked.text,
        mnemonic,
        mnemonic_byte,
    })
}

/// The seven titles the bar draws, in the catalogue's language.
pub fn titles() -> Vec<String> {
    (0..MENUS.len())
        .filter_map(|index| title(index).map(|title| title.text))
        .collect()
}

/// The **title** the bar draws for the menu called `label` (its English
/// identity), in the person's language.
pub fn title_of(label: &str) -> Option<String> {
    MENUS
        .iter()
        .position(|m| m.label == label)
        .and_then(title)
        .map(|title| title.text)
}

/// The menu a label names, or `None` when the label is not one of the seven.
pub fn menu(label: &str) -> Option<&'static Menu> {
    MENUS.iter().find(|m| m.label == label)
}

/// The letter the menu called `label` answers to, or `None` when the bar has no
/// such menu.
///
/// The **drawn** letter: the catalogue's marked letter when there is one, and
/// the table's [`Menu::mnemonic`] otherwise. The painter's underline and the
/// keyboard's `Alt`+letter are the same fact.
pub fn mnemonic_of(label: &str) -> Option<char> {
    MENUS
        .iter()
        .position(|m| m.label == label)
        .and_then(mnemonic_at)
}

/// The letter the menu at `index` in the bar answers to, or `None` when the bar
/// has no such menu.
///
/// **By index**, because the painter holds the catalogue's **title** and not the
/// English identity: in Serbian the label is *Prikaz* and [`mnemonic_of`] would
/// find no menu. The index is the bar's own (`Hit::MenuItem(i)`), and
/// `the_menus_are_the_menu_bar_s_labels_in_its_order` pins the order.
pub fn mnemonic_at(index: usize) -> Option<char> {
    title(index).map(|title| title.mnemonic)
}

/// The letter the menu at `index` answers to **and where that letter stands**,
/// as a byte offset into the title [`titles`] draws.
///
/// The pair is what the painter needs and one call is enough for it: the letter
/// chooses the glyph's identity and the offset chooses **which** glyph. `Tools`
/// answers to its second letter, and a translation that marks a letter the
/// sentence also carries earlier is underlined at the marker's position and not
/// at `text.find`'s.
pub fn mnemonic_mark_at(index: usize) -> Option<(char, usize)> {
    let title = title(index)?;
    Some((title.mnemonic, title.mnemonic_byte?))
}

/// How many rules a menu's table draws, counted **after** the merge rule.
///
/// The rule is `context_menu::rule_is_kept`'s — a rule that separates a group of
/// one row from its neighbour is not a boundary — so the count is the answer the
/// built rows carry ([`OpenMenu::open`]), and not the number of `after_rule()`
/// calls the table happens to hold.
pub fn separators_in(entries: &[MenuBarEntry]) -> usize {
    let flags: Vec<bool> = entries.iter().map(|e| e.separator_before).collect();
    crate::context_menu::count_rules(&flags)
}

/// The menu whose mnemonic is `letter`, or `None` when no menu answers to it.
///
/// **Case-insensitive**, because `Alt+o` and `Alt+Shift+O` are the same gesture to
/// the person pressing it: the character winit reports follows the layout and the
/// shift key, and a mnemonic that only answered one case would look broken on a
/// keyboard with `Caps Lock` down.
///
/// The folding itself is [`emuterra_session::i18n::mnemonic_matches`]'s — the one
/// answer the bar and the open menu's rows share, and the Unicode one, because a
/// marked letter may be `č`, `ž` or `đ`.
pub fn menu_for_mnemonic(letter: char) -> Option<&'static Menu> {
    (0..MENUS.len())
        .find(|index| {
            mnemonic_at(*index)
                .is_some_and(|mnemonic| emuterra_session::i18n::mnemonic_matches(mnemonic, letter))
        })
        .map(|index| &MENUS[index])
}

/// The menu **next** to `label` in the bar, in the direction of `step`.
///
/// ## Why the bar's order and not an alphabet
///
/// The keyboard moves **along the bar**, the way it does in every program with a
/// menu bar: `Right` opens the menu to the right of the one that is open, and
/// `Left` the one to the left. The bar's order is [`MENUS`], which is
/// [`crate::chrome::MENU_ITEMS`]' order — the two are asserted to be the same
/// list, so the keyboard and the bar cannot disagree about which menu is next.
///
/// ## `None` at the ends
///
/// `Left` on the first menu and `Right` on the last **do nothing**, and the key is
/// still **consumed**: a menu bar that wrapped round would put `Help` next to
/// `Terminal`, and a person pressing `Right` at the end of the bar expects
/// nothing to happen rather than a menu from the other side of the screen.
pub fn neighbour(label: &str, step: isize) -> Option<&'static str> {
    let i = MENUS.iter().position(|m| m.label == label)? as isize;
    let j = i + step;
    if j < 0 || j >= MENUS.len() as isize {
        return None;
    }
    Some(MENUS[j as usize].label)
}

/// One row of an **open** drop-down, with its hint resolved.
///
/// The **runtime** row and not the table's row, because the table holds a
/// [`Chord`] and the panel has to draw the chord **this person** pressed — and the
/// reason a row that is not built carries is the other half of the same column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuBarRow {
    /// What the row says — the catalogue's sentence for this row, read when the
    /// menu opens, so the row speaks the language the window is in.
    pub label: String,
    /// The right-hand column: the chord, or the reason the row is disabled.
    pub hint: Option<String>,
    /// What choosing the row does.
    pub action: ChromeAction,
    /// Whether the row's marker is drawn — a toggle that is **on**.
    pub checked: bool,
    /// Whether a **group separator** stands above this row, copied from the
    /// table's [`MenuBarEntry::separator_before`].
    pub separator_before: bool,
    /// The letter this row answers to **while its menu is open**: the
    /// catalogue's marked letter, or the table's [`MenuBarEntry::mnemonic`] when
    /// the value does not mark one.
    pub mnemonic: Option<char>,
    /// **Where** [`Self::mnemonic`] stands in [`Self::label`], as a byte offset
    /// into the label before it is ellipsized.
    ///
    /// The catalogue's marker position when the value marks a letter, and the
    /// letter's first occurrence when the table's letter is the fallback — the
    /// painter underlines that glyph.
    pub mnemonic_byte: Option<usize>,
}

impl MenuBarRow {
    /// The reason the row is drawn disabled, if it is.
    pub fn disabled_reason(&self) -> Option<&'static str> {
        match self.action {
            ChromeAction::NotBuilt(why) => Some(why),
            _ => None,
        }
    }
}

impl crate::context_menu::MenuRow for MenuBarRow {
    fn label(&self) -> &str {
        &self.label
    }

    fn hint(&self) -> Option<&str> {
        self.hint.as_deref()
    }

    fn has_marker(&self) -> bool {
        matches!(self.action, ChromeAction::ToggleSidebar)
    }

    fn checked(&self) -> bool {
        self.checked
    }

    fn disabled(&self) -> bool {
        self.disabled_reason().is_some()
    }

    fn separator_before(&self) -> bool {
        self.separator_before
    }

    fn mnemonic(&self) -> Option<char> {
        self.mnemonic
    }

    fn mnemonic_byte(&self) -> Option<usize> {
        self.mnemonic_byte
    }
}

/// The open drop-down: which menu, where it was opened, which row the keyboard is
/// on, and the rows themselves.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenMenu {
    /// The menu-bar label that is open.
    pub label: &'static str,
    /// Where it was opened, in pixels — the label's left edge, under the bar.
    pub at: (f32, f32),
    /// The row `Up`/`Down` is on. `None` until a key moves it.
    ///
    /// `None` rather than `Some(0)`, for the reason
    /// [`crate::chrome::ContextMenuState::selected`] gives: "nothing is
    /// highlighted" has to be expressible, or the first `Down` skips the first row.
    pub selected: Option<usize>,
    /// The rows, with their hints resolved.
    pub rows: Vec<MenuBarRow>,
}

impl OpenMenu {
    /// The menu `label` opens, with its rows resolved, or `None` when the label is
    /// not one of the seven.
    ///
    /// The **rows are built here** and not read from the table, because the hint a
    /// row prints is the person's own chord and the table holds the binding's
    /// **name** rather than the chord.
    ///
    /// The rows are also where the **merge rule** is applied
    /// (`context_menu::rule_is_kept`): the table keeps the group boundaries as
    /// authored, and a rule whose group above holds one row is not one of them.
    /// The painter (`chrome::bar_rows`) and the hit map read these rows and no
    /// other, so a rule cannot be drawn where the map does not have it.
    pub fn open(
        label: &str,
        at: (f32, f32),
        bindings: &crate::app::Bindings,
        state: &MenuBarState,
    ) -> Option<OpenMenu> {
        let m = menu(label)?;
        let entries: Vec<&MenuBarEntry> = m
            .entries
            .iter()
            .filter(|e| e.action != ChromeAction::StopMacro || state.recording)
            .collect();
        let flags: Vec<bool> = entries.iter().map(|e| e.separator_before).collect();
        let rows = entries
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let marked =
                    emuterra_session::i18n::split_marker(&emuterra_session::tr!(e.label_key));
                let mnemonic = marked.letter.or(e.mnemonic);
                let mnemonic_byte = marked
                    .letter_byte
                    .or_else(|| mnemonic.and_then(|letter| marked.text.find(letter)));
                MenuBarRow {
                    label: marked.text,
                    hint: e
                        .chord
                        .map(|c| c.text(bindings))
                        .or_else(|| e.disabled_reason().map(str::to_string)),
                    action: e.action,
                    checked: match e.action {
                        ChromeAction::ToggleSidebar => state.sidebar_visible,
                        _ => false,
                    },
                    separator_before: crate::context_menu::rule_is_kept(&flags, i),
                    mnemonic,
                    mnemonic_byte,
                }
            })
            .collect();
        Some(OpenMenu {
            label: m.label,
            at,
            selected: None,
            rows,
        })
    }

    /// The next row `Down` goes to, or the same one at the end.
    ///
    /// **Wraps round**, for the reason
    /// [`crate::chrome::ContextMenuState::move_down`] gives: a menu where `Down`
    /// does nothing at the bottom is a menu a person cannot tell from a broken one.
    pub fn move_down(&mut self) -> Option<usize> {
        let n = self.rows.len();
        self.selected = Some(match self.selected {
            None => 0,
            Some(i) if i + 1 >= n => 0,
            Some(i) => i + 1,
        });
        self.selected.filter(|_| n > 0)
    }

    /// The row `Up` goes to.
    pub fn move_up(&mut self) -> Option<usize> {
        let n = self.rows.len();
        self.selected = Some(match self.selected {
            None => n.saturating_sub(1),
            Some(0) => n.saturating_sub(1),
            Some(i) => i - 1,
        });
        self.selected.filter(|_| n > 0)
    }

    /// Highlights the **first enabled** row and answers where it went.
    ///
    /// ## Why "first enabled" and not `0`
    ///
    /// Because `Ctrl+F10` opens the menu for a person with no pointer, and a menu
    /// that opens on a row that does nothing leaves `Enter` doing nothing — the
    /// "a key that appears to do nothing" this project keeps finding. A menu whose
    /// first row is not built (a phase that has not arrived) opens on the first row
    /// that is, and `None` means the menu has no enabled row at all: a menu nobody
    /// can use from the keyboard, which the caller reports rather than hides.
    pub fn select_first_enabled(&mut self) -> Option<usize> {
        let first = self
            .rows
            .iter()
            .position(|row| row.disabled_reason().is_none());
        self.selected = first;
        first
    }

    /// The row a **bare** letter reaches while this menu is open, if it has
    /// one.
    ///
    /// The **shared** look-up ([`crate::context_menu::row_for_mnemonic`]), so
    /// "a disabled row answers to nothing" is one rule on both surfaces. The
    /// table's [`MenuBarEntry::mnemonic`] is the only thing that says which row
    /// a letter names; `Alt` is not required — that is the bar's own gesture,
    /// and it opens a menu rather than a row.
    pub fn row_for_mnemonic(&self, letter: char) -> Option<usize> {
        crate::context_menu::row_for_mnemonic(&self.rows, letter)
    }
}

/// The text the sidebar's edge shows when the pointer rests on it.
///
/// **One sentence and not two**, and the words are the two gestures that actually
/// work: the edge can be **dragged** and it can be **double-clicked**. A tooltip
/// that named a third gesture nobody has would be a promise.
///
/// The **key** of the sentence: the tooltip's words are the catalogue's, so a
/// Serbian window says the two gestures in Serbian.
pub const SIDEBAR_EDGE_TOOLTIP_KEY: &str = "status.sidebar-edge-tooltip";

/// The text the sidebar's edge shows when the pointer rests on it, in the
/// language the window speaks.
pub fn sidebar_edge_tooltip() -> String {
    emuterra_session::tr!(SIDEBAR_EDGE_TOOLTIP_KEY)
}

/// Whether the tooltip is due, given when the pointer arrived and how long the
/// delay is.
///
/// **A function and not a rule inside the painter**, for the reason every other
/// decision in this window is one: the delay is a **setting**, and a comparison
/// buried in a painter is a comparison no test can reach.
///
/// `None` means the pointer is not on the edge, so there is nothing to show.
pub fn tooltip_due(
    since: Option<std::time::Instant>,
    now: std::time::Instant,
    delay_ms: u64,
) -> bool {
    let Some(since) = since else {
        return false;
    };
    now.duration_since(since).as_millis() >= u128::from(delay_ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bindings the default settings produce.
    fn bindings() -> crate::app::Bindings {
        crate::app::Bindings::from_settings(&emuterra_session::Settings::default())
            .expect("the default bindings parse")
    }

    #[test]
    fn the_menus_are_the_menu_bar_s_labels_in_its_order() {
        let labels: Vec<&str> = MENUS.iter().map(|m| m.label).collect();
        let bar: Vec<&str> = crate::chrome::MENU_ITEMS.to_vec();
        assert_eq!(
            labels, bar,
            "the bar and the menus disagree about their order"
        );
    }

    #[test]
    fn every_menu_has_at_least_one_row() {
        for m in MENUS.iter() {
            assert!(
                !m.entries.is_empty(),
                "the `{}` menu opens an empty panel",
                m.label
            );
        }
    }

    /// `Ctrl+F10`'s row is the first **enabled** one, and a menu with none says so.
    ///
    /// A made-up menu and not one of the seven: every shipped menu's first row is
    /// built today, so `Some(0)` would pass against a rule that is a `0` written in
    /// the opener. The disabled row here is the state a menu is in when its first
    /// row belongs to a phase that has not arrived.
    #[test]
    fn opening_from_the_keyboard_highlights_the_first_enabled_row() {
        fn row(label: &'static str, action: ChromeAction) -> MenuBarRow {
            MenuBarRow {
                label: label.to_string(),
                hint: None,
                action,
                checked: false,
                separator_before: false,
                mnemonic: None,
                mnemonic_byte: None,
            }
        }
        let mut open = OpenMenu {
            label: "Terminal",
            at: (0.0, 0.0),
            selected: None,
            rows: vec![
                row("Not yet", ChromeAction::NotBuilt("a later phase")),
                row("New local shell", ChromeAction::NewLocalSession),
                row("Close tab", ChromeAction::CloseTab),
            ],
        };
        assert_eq!(
            open.select_first_enabled(),
            Some(1),
            "the highlight went to a row that does nothing"
        );
        assert_eq!(open.selected, Some(1), "and the selection is the same fact");

        let mut empty = OpenMenu {
            label: "Terminal",
            at: (0.0, 0.0),
            selected: Some(0),
            rows: vec![row("Not yet", ChromeAction::NotBuilt("a later phase"))],
        };
        assert_eq!(
            empty.select_first_enabled(),
            None,
            "a menu with no enabled row claimed one"
        );
        assert_eq!(empty.selected, None);
    }

    #[test]
    fn the_view_menu_holds_a_checked_show_sidebar() {
        let view = menu("View").expect("the View menu");
        let row = view
            .entries
            .iter()
            .find(|e| e.label_key == "menu-view.show-sidebar")
            .expect("View holds Show sidebar");
        assert_eq!(row.action, ChromeAction::ToggleSidebar);
        assert_eq!(row.chord, Some(Chord::SidebarToggle));
        assert!(row.has_marker(), "and it carries a tick");
    }

    #[test]
    fn the_sessions_menu_holds_the_two_windows() {
        let sessions = menu("Sessions").expect("the Sessions menu");
        let manage = sessions
            .entries
            .iter()
            .find(|e| e.label_key == "menu-sessions.manage-hosts")
            .expect("Sessions holds Manage hosts…");
        assert_eq!(manage.action, ChromeAction::ManageHosts);
        assert_eq!(
            manage.disabled_reason(),
            None,
            "the row is built: it opens the host manager"
        );
        let import = sessions
            .entries
            .iter()
            .find(|e| e.label_key == "menu-sessions.import-from-ssh-config")
            .expect("Sessions holds Import from SSH config…");
        assert_eq!(import.action, ChromeAction::ImportHosts);
        assert_eq!(
            import.disabled_reason(),
            None,
            "the row is built: it opens the import checklist"
        );
    }

    /// The chord a row prints is **this person's** chord, not the schema's default.
    #[test]
    fn a_row_prints_the_bindings_own_chord() {
        let b = bindings();
        assert_eq!(
            Chord::SidebarToggle.text(&b),
            "Ctrl+Shift+J",
            "the row prints the chord the settings say"
        );
        // And it is the chord the **window** answers with, which is the claim that
        // matters: a printed chord that does something else is the defect
        // `menu_chord_conflicts` exists to catch.
        let key = crate::app::key_from(winit::keyboard::Key::Character("J".into()), {
            let mut m = winit::keyboard::ModifiersState::empty();
            m.insert(winit::keyboard::ModifiersState::CONTROL);
            m.insert(winit::keyboard::ModifiersState::SHIFT);
            m
        });
        assert!(
            b.sidebar_toggle.matches(&key),
            "and the window answers with it"
        );
    }

    #[test]
    fn the_tooltip_says_the_two_gestures_that_work() {
        assert_eq!(
            sidebar_edge_tooltip(),
            "drag to resize · double-click to hide",
            "the tooltip says the two gestures that work"
        );
    }

    #[test]
    fn the_tooltip_waits_for_its_delay() {
        let now = std::time::Instant::now();
        assert!(
            !tooltip_due(None, now, 500),
            "no pointer on the edge means no tooltip"
        );
        assert!(
            !tooltip_due(Some(now), now, 500),
            "the pointer has just arrived"
        );
        assert!(
            !tooltip_due(Some(now), now + std::time::Duration::from_millis(499), 500),
            "499 ms is not 500 ms"
        );
        assert!(
            tooltip_due(Some(now), now + std::time::Duration::from_millis(500), 500),
            "500 ms is 500 ms"
        );
    }
}
