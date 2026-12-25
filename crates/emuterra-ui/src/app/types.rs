use super::*;

/// What the window should do about a key press.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Not ours: the key goes to the shell, or is ignored.
    Write(Vec<u8>),
    /// The application's own binding fired.
    Quit,
    /// Close the active tab, and the window with it when it was the last one.
    CloseTab,
    /// Show or hide the instrumentation overlay.
    ToggleOverlay,
    /// The key has no meaning here and no meaning for the shell either.
    None,
    /// The design: `Enter` with an image focused opens its actions. `Enter` with
    /// an image focused opens its actions.
    ///
    /// An `Action` and not a `Write(CR)` because the key must **not** reach the
    /// shell: `Enter` in a terminal is "run this line", and a user who clicked an
    /// image and pressed `Enter` to look at it must not also submit whatever they
    /// had typed. That is the whole reason this is decided before
    /// `action_for`, which is where the bindings are consulted.
    ImageActions,
    /// Open or close the sidebar filter (`Ctrl+Shift+S`).
    ///
    /// While the filter has the keyboard, **no** other binding fires and no byte
    /// reaches a shell — a filter that types a host name and also runs it is a
    /// filter that connects to the wrong machine.
    ToggleFilter,
    /// Open the menu bar's **first** menu from the keyboard, with its first enabled
    /// row highlighted.
    ///
    /// An `Action` and not a `Write` for the reason [`Action::ShowHelp`] is one:
    /// `Ctrl+F10` would otherwise reach the shell as an escape sequence, and the
    /// menu bar is the window's own chrome. The row is picked by
    /// [`crate::menu_bar::OpenMenu::select_first_enabled`], so "the first row" is one
    /// rule and not a `0` written in two places.
    OpenMenuBar,
    /// Move the keyboard to the **next** (`1`) or the **previous** (`-1`) focus
    /// region: Terminal → Tree → Tabs → Terminal.
    ///
    /// A payload rather than two variants for the reason
    /// [`Action::SplitPane`] carries an axis: the two directions are one cycle walked
    /// two ways, and a third region would otherwise be six arms instead of one.
    FocusRegion(i8),
    /// The terminal's font size, one step in some direction.
    ///
    /// One variant carrying [`crate::mouse::Zoom`] and not three variants, because the three
    /// routes to a zoom are `Ctrl+wheel`, `Ctrl+plus`/`minus` and `Ctrl+0`, and three ways of
    /// naming the same three things is how they drift.
    ///
    /// **Checked last of the application's own bindings**, because it is the weakest promise:
    /// it must never shadow a sequence a remote shell or a running program wants, and the
    /// three above it are the ones a person reaches for when the window is in a state they did
    /// not expect.
    Zoom(crate::mouse::Zoom),
    /// Bring the view back to the live bottom.
    ///
    /// The same action as a click on the scrollbar's *↓ N new lines* pill, and it is an
    /// `Action` and not a `Write` for the reason [`Action::ImageActions`] gives: the key
    /// must **not** reach the shell. `Shift+End` would otherwise go to the shell as
    /// `CSI 1;2F` and do nothing visible here, which is precisely the "a key that does
    /// nothing at all" this enum's docs keep naming.
    JumpToBottom,
    /// `Shift+PageUp` / `Shift+PageDown` scroll the history one page
    /// (`-1` older, `1` newer) and `Shift+Home` goes to the oldest line (`0`), the
    /// xterm / other clients behaviour. Never reaches the shell as `2~`.
    ScrollHistory(i8),
    /// Open or close the scrollback search. The same action as `Ctrl+Shift+F` reaches
    /// and the same one [`chrome::ChromeAction::FindInScrollback`] names, and it is an
    /// `Action` for the reason [`Action::JumpToBottom`] is one: the chord must **not**
    /// reach the shell as `^F` (forward-char) and do nothing visible here.
    FindInScrollback,
    /// Open the help panel.
    ///
    /// An `Action` and not a `Write` for the reason [`Action::JumpToBottom`] is one: the
    /// key must **not** reach the shell. `F1` would otherwise arrive as an escape
    /// sequence some shells answer and some ignore, which is the "a key that does
    /// nothing at all" this enum's docs keep naming.
    ShowHelp,
    /// Cut the active pane in two.
    ///
    /// An `Action` and not a `Write` for the reason [`Action::JumpToBottom`] is one:
    /// `Ctrl+Shift+E` would otherwise reach the shell as `^E` — *end of line* — and
    /// move the cursor rather than split anything.
    ///
    /// The axis is a **payload** rather than two variants, because the two are the
    /// same operation with an argument and [`crate::chrome::ChromeAction::SplitPane`]
    /// carries the same value: one rule, one name, and a switch that gains a cut
    /// gains it in both places or in neither.
    SplitPane(crate::split::SplitAxis),
    /// Move the focus to the **next pane** of the active tab, in reading order.
    ///
    /// An `Action` and not a `Write` for the reason [`Action::JumpToBottom`] is
    /// one: the chord must **not** reach the shell as a control character and do
    /// nothing visible here.
    NextPane,
    /// Move the focus to the **previous pane** of the active tab, in reading
    /// order.
    PrevPane,
    /// Move the focused pane into a **new window** of this process, with its
    /// session running.
    ///
    /// The window **asks** for it and the **router** carries it out: a window
    /// may only be created from a running loop, and the router is the thing
    /// that holds the windows.
    Detach,
    /// Close **this** window, and leave the program's other windows
    /// running.
    ///
    /// The answer to a *close this window* — the confirm panel's *Close* —
    /// and not the program's end: the router ends the program only when the
    /// **last** window goes.
    CloseWindow,
    /// Exchange the focused pane with its neighbour.
    ///
    /// The **session** moves and the rectangle does not: the pane that was
    /// focused takes its neighbour's place on the screen, so the split's ratios
    /// stay where they are. `true` is the **next** pane in reading order and
    /// `false` the previous one.
    SwapPane(bool),
    /// Turn the focused pane into **four** panes.
    Quad,
    /// Collapse the sidebar, or bring it back.
    ///
    /// The **same** operation the double click on the sidebar's edge does and the
    /// same one *View → Show sidebar* does: all three go through
    /// [`crate::splitter::toggle_collapse`], so "collapsed" is one rule in one place.
    ///
    /// An `Action` and not a `Write` for the reason [`Action::JumpToBottom`] is one:
    /// a chord that is not the window's own would reach the shell as a control
    /// character and do nothing visible here.
    ToggleSidebar,
    /// Open the **parallel dialog** — `ui.parallel_key`.
    ///
    /// The **same** operation the *Tools → Run on many hosts…* row performs,
    /// through the **same** function, so the key and the row cannot open
    /// different panels.
    ///
    /// An `Action` and not a `Write` for the reason [`Action::JumpToBottom`] is one:
    /// a chord that is not the window's own would reach the shell as a control
    /// character and do nothing visible here.
    OpenParallel,
    /// Open the **tunnels panel** — `ui.tunnels_key`.
    ///
    /// The **same** operation the *Tools → Port forwarding…* row performs,
    /// through the **same** function, so the key and the row cannot open
    /// different panels.
    ///
    /// An `Action` and not a `Write` for the reason [`Action::JumpToBottom`] is one:
    /// a chord that is not the window's own would reach the shell as a control
    /// character and do nothing visible here.
    OpenTunnels,
    /// Open the **command palette** — `ui.command_palette_key` (`Ctrl+Shift+Y`).
    CommandPalette,
    /// Read the ssh config and the bookmarks again and refresh the sidebar
    /// tree — `ui.reload_ssh_config_key` (`Ctrl+Shift+R`).
    ReloadSshConfig,
    /// Turn broadcast on, or off again.
    ///
    /// An `Action` and not a `Write` for the reason [`Action::JumpToBottom`] is one:
    /// `Ctrl+Shift+B` would otherwise reach the shell as `^B` — *back one character* —
    /// and move the cursor instead of switching a mode that sends the **next** keystroke
    /// to three machines.
    ToggleBroadcast,
    /// Leave **MultiExec** — close the grid and come back to the view the mode
    /// opened from.
    ///
    /// An `Action` and not a `Write` for the reason [`Action::OpenMenuBar`] is
    /// one: the key must not reach the shell as an escape sequence.
    ExitMultiExec,
    /// Open a new tab, as the `+` button does.
    ///
    /// The **same** operation the `+` button performs — [`Self::open_local_tab`] — and
    /// not a second one, because a key and a button that opened different things would
    /// be two features wearing one name.
    ///
    /// An `Action` and not a `Write` for the reason [`Action::JumpToBottom`] is one:
    /// the chord must **not** reach the shell as a control character and do nothing
    /// visible here.
    NewTab,
    /// A new window of this process.
    NewWindow,
    /// Move to the next tab, wrapping round.
    ///
    /// The cycle runs over the **tab strip's** tabs — the pinned Home tab included
    /// when `ui.home_tab` is on — because the strip is what the cycle moves along.
    NextTab,
    /// Move to the previous tab, wrapping round.
    PrevTab,
    /// Paste the clipboard into the active terminal.
    ///
    /// The **same** operation the context menu's *Paste* row performs —
    /// [`Self::paste_from_clipboard`] — and not a second one. The bracketing, the
    /// analysis and the confirmation panel are that function's, so a paste from the
    /// keyboard and a paste from the menu are the same paste.
    Paste,
    /// Copy the selection to the clipboard.
    ///
    /// The **same** operation the context menu's *Copy* row performs —
    /// [`Self::copy_to_clipboard`] — and not a second one, so the key and the
    /// row copy the same text with the same limit and the same confirmation.
    ///
    /// An `Action` and not a `Write` for the reason [`Action::JumpToBottom`]
    /// is one: the chord must **not** reach the shell as `^C` (which would
    /// interrupt the program) and do nothing visible here.
    Copy,
    /// Enter **copy mode** — `terminal.copy_mode_key`.
    ///
    /// The mode is the **window's own**: every key while it is on is consumed
    /// by the window and **nothing** reaches the program, so the program's
    /// keyboard mode was never changed and there is nothing to restore.
    ///
    /// An `Action` and not a `Write` for the reason [`Action::JumpToBottom`]
    /// is one: the chord must **not** reach the shell as `^@` and do nothing
    /// visible here.
    CopyMode,
    /// Select the whole history and the whole screen.
    ///
    /// The **same** operation the context menu's *Select All* row performs —
    /// [`Self::select_all`] — and not a second one, so the key and the row
    /// select the same text.
    ///
    /// An `Action` and not a `Write` for the reason [`Action::Copy`] is one:
    /// the chord must **not** reach the shell as `^A` and do nothing visible
    /// here.
    SelectAll,
    /// Select from the cursor back to the start of the line it is on.
    ///
    /// The **same** operation the context menu's *Select to Line Start* row
    /// performs — [`Self::select_to_line_start`] — and not a second one.
    SelectToLineStart,
    /// Select from the cursor to the end of the line it is on.
    ///
    /// The **same** operation the context menu's *Select to Line End* row
    /// performs — [`Self::select_to_line_end`] — and not a second one.
    SelectToLineEnd,
    /// Clear the scrollback; the screen stays.
    ///
    /// The **same** operation the toolbar's *View* button and the menu's
    /// *Clear Scrollback and Screen* row perform —
    /// [`crate::chrome::ChromeAction::ClearScrollback`] — and not a second
    /// one: a clear that counts its lines in one place and reports them in
    /// another is two answers to "what did the clear do".
    ClearScrollback,
    /// Give the sidebar's search box the keyboard.
    ///
    /// The **same** operation a click on the box performs, so the key and the click
    /// cannot disagree about what the box does when it has the keyboard.
    FocusQuickConnect,
    /// Open the **AI palette** — `Ctrl+Shift+I`.
    ///
    /// A **`global`** action (the palette is the window's, and it has to work
    /// while a widget has the keyboard), and an `Action` and not a `Write` for
    /// the reason [`Action::JumpToBottom`] is one: the chord must **not**
    /// reach the shell as `^I` (which is *tab*) and do nothing visible here.
    ///
    /// With `ai.enabled = false` the palette is **not built** and the window
    /// says why — the same rule the context menu's *Ask AI…* row follows.
    AiPalette,
    /// Move the view to the **previous** prompt — `terminal.prev_prompt_key`.
    ///
    /// ## Why it is an `Action` and not a `Write`
    ///
    /// Because the key is **taken** when there is a prompt to go to, and
    /// **given back** when there is not: `Alt+Up` is a program's key too
    /// (`readline` moves the history with it), and a window that swallowed it
    /// would break every shell that uses it.
    ///
    /// The **decision** needs the grid — how many prompts there are and where
    /// the view is — so it is made in [`TerminalApp::press`] and not in
    /// [`action_for`], which knows nothing but the key.
    PrevPrompt,
    /// Move the view to the **next** prompt — `terminal.next_prompt_key`.
    ///
    /// The other half of [`Action::PrevPrompt`], and the same rule: the key is
    /// the program's when there is no prompt below to go to.
    NextPrompt,
    /// Put the **last command** back on the line — `terminal.rerun_key`.
    ///
    /// ## Why it is an `Action` and not a `Write`
    ///
    /// Because the bytes it writes are **not** a keystroke: they are the
    /// command's text, read off the screen, and they go out **without** a line
    /// ending — so the person presses `Enter` and the command is theirs to
    /// run. A `Write` would be the shell's own key, and the shell's own key
    /// is not a command the window read off the screen.
    ///
    /// The key is **given back** when there is no command to put back: `F3`
    /// belongs to `mc` and to `htop`, and both run on the alternate screen.
    Rerun,
    /// Mark the **cursor's line** as a prompt — `terminal.mark_prompt_key`.
    ///
    /// ## Why it sends nothing
    ///
    /// Because it is the **window's** mark, not the shell's: a shell without
    /// the integration still gets prompt jumps, and a mark that was written
    /// into the program's output would be a mark the program could forge.
    MarkPrompt,
}

/// What the Home tab's content area says.
///
/// A **free function** and not only a method, because `frame_parts` needs it while
/// `ChromeState` holds a borrow of `self` and the icon resolver needs
/// `&mut self.window`. Called as a method it would borrow **all** of `self`
/// immutably and the two would conflict — the same reason `paint_chrome` takes the
/// window and the config as arguments rather than `&mut self`. Taking the two
/// `&'a str`s keeps the borrow on the fields they came from, which do not overlap.
pub fn home_content<'a>(
    hosts: usize,
    config_path: Option<&'a str>,
    quick_connect: chrome::QuickConnect<'a>,
    onboarding: &'a [crate::onboarding::OnboardingStep],
    recent_connections: &'a [emuterra_session::recent_connections::RecentConnection],
    recent_enabled: bool,
) -> chrome::HomeContent<'a> {
    chrome::HomeContent {
        hosts,
        config_path,
        quick_connect,
        onboarding,
        recent_connections,
        recent_enabled,
    }
}

/// The **blank grid** the Home tab draws — with **no cursor**.
///
/// ## Why the Home tab has a grid at all
///
/// The renderer draws a grid, and the Home page is drawn **over** the terminal
/// band; the grid behind it is empty. The window needs one so the renderer's
/// "one grid per pane" shape holds on the Home tab too.
///
/// ## Why the cursor is off
///
/// The Home tab owns **no session**: there is no terminal, so there is no caret,
/// and nothing is waiting for a keystroke. An empty grid's cursor is nevertheless
/// **visible** and sits at `(0, 0)`.
///
/// The cursor is the grid's own (`DECSCNM`-style) state, and the **snapshot** the
/// renderer reads carries it as `cursor.visible` — so hiding it here is what stops
/// the bar being drawn, with no change to the renderer and no new flag.
///
/// ## Why a function and not a line in the painter
///
/// The grid is **cached** (`blank_grid`) and rebuilt only when the cell count
/// changes, so the cursor has to be off **when the grid is built** — a line that
/// hid it on every frame would be a second answer to "is the Home tab's caret
/// drawn", and the cache would keep the first one.
pub fn home_grid(cols: u16, rows: u16) -> emuterra_termcore::Grid {
    let mut g = emuterra_termcore::Grid::new(cols, rows);
    // The one mode the Home tab's grid has that a terminal's does not: **no
    // cursor**. See the function's own doc for why.
    g.modes_mut().cursor_visible = false;
    g
}

/// Whether `Enter` opens the image menu rather than going to the shell.
///
/// The two conditions it refuses are the two ways this can be wrong:
///
/// * **no image is focused** — then `Enter` is `CR` and the shell wants it;
/// * **`images.actions = "none"`** — then the menu would open with no rows in it,
///   and swallowing `Enter` anyway would leave the user with a key that does
///   nothing at all.
pub fn image_actions_key(k: &emuterra_termcore::Key) -> bool {
    matches!(k.code, emuterra_termcore::KeyCode::Enter) && !k.shift && !k.ctrl && !k.alt
}

/// The toolbar/menu label whose action is [`chrome::ChromeAction::NewLocalSession`].
///
/// The Home tab's *Start local terminal* button runs **this** label through
/// [`TerminalApp::run_chrome_action`] rather than calling `open_local_tab` itself, so
/// "what a local session button does" is one row of one table. The name is the string
/// the toolbar's table is keyed by, and `tests/chrome_actions.rs` walks every row of
/// that table — so a typo here would surface as *no action is defined for this button*
/// in the status strip, which is the honest failure rather than a silent one.
pub const HOME_START_ACTION: &str = "toolbar.session";

/// The toolbar's actions that **no menu-bar row carries**, paired with the binding that
/// reaches them.
///
/// *"All actions reachable by keyboard, no mouse only path"*. Every built toolbar button
/// has a path, and there are two kinds: a **menu-bar row** does the same
/// [`crate::chrome::ChromeAction`] (so `Ctrl+F10`, the arrows and `Enter` reach it), or a
/// **binding** does, and the binding is a row of `emuterra_session::keybinds::KEYBINDINGS`
/// — in the one table, printed by `emt keybinds list` and rebindable.
///
/// This table is the second kind, and it holds only what the first cannot: `Split` is
/// `terminal.split_vertical_key`, and `Exit` is `terminal.quit_key`. Both are checked
/// against the toolbar and against the table by
/// `crates/emuterra-ui/tests/keyboard_paths.rs::every_toolbar_action_has_a_keyboard_path`,
/// so a new button without a path fails the day it is added.
pub const TOOLBAR_KEY_PATHS: &[(crate::chrome::ChromeAction, &str)] = &[
    // The *Split* button opens a **menu** of four modes, so its keyboard path is the
    // first of the cuts it offers — the vertical split's `terminal.split_vertical_key`.
    // The menu's own rows are reached from the panel's keyboard, and every one of them is
    // a `ContextAction` this table checks through its `Action` (`menu_item_action`).
    (
        crate::chrome::ChromeAction::OpenSplitMenu,
        "terminal.split_vertical_key",
    ),
    // The toolbar's *View* opens the menu bar's View drop-down; the key that
    // reaches that menu is `ui.menu_bar_key` (the menu bar is the keyboard's
    // door to it, and the rows inside are the panel's own).
    (crate::chrome::ChromeAction::OpenMenu, "ui.menu_bar_key"),
    // The toolbar's *MultiExec* opens the **grid**, and the grid is a menu-bar
    // row of its own (*View → Multi-execution mode*) — the walk above finds it
    // there. The broadcast alone keeps `terminal.broadcast_key`, which is no longer
    // a toolbar button's path and is proved by `tests/tabs_broadcast.rs`.
    (crate::chrome::ChromeAction::Quit, "terminal.quit_key"),
];

/// Where the keyboard is going.
///
/// ## Why this is not a boolean
///
/// Two places take the keyboard — the terminal and the sidebar's search box — and a
/// boolean cannot say which is which without a name at every use. It is also the
/// answer to "why did my `w` not appear in the shell", which is a question a test and
/// a bug report both need to be able to ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Focus {
    /// The terminal: every key is a key for the shell.
    #[default]
    Terminal,
    /// The scrollback search's field over the grid: it owns every key —
    /// printable keys are text, `Enter` finds the next match, `Esc` closes it,
    /// and the four chords select/copy/paste/cut.
    Search,
    /// A panel is over the window and has the keyboard.
    ///
    /// ## Why this is a variant and not a flag on the panel
    ///
    /// Because `focus()` is the window's answer to "where does the keyboard go", and a
    /// window that answered `Terminal` while every keystroke was being swallowed by a
    /// panel would be lying about the one thing a stuck keyboard gets diagnosed with.
    /// It is a fourth variant rather than a fifth `Field`, because a panel is not a field
    /// to type into — the two read-only panels need none, and a panel with
    /// inputs gets them through [`crate::modal::Modal`]'s own focus.
    Modal,
    /// The **session tree** has the keyboard.
    ///
    /// The tree's keys are the ones [`tree_key_of`] already names. `Escape` gives
    /// the region back and is the one key the tree does **not** pass on.
    Tree,
    /// The **tab strip** has the keyboard.
    ///
    /// `Left`/`Right` move the cursor, `Enter` shows the tab the cursor is on,
    /// `Delete` closes it, and `Escape` gives the keyboard back to the terminal.
    /// **No key reaches the shell** while this has the keyboard: the strip is not a
    /// field a byte can fall through, and a stray `^C` sent to the program while a
    /// person was looking at their tabs would interrupt something they were not
    /// looking at.
    Tabs,
    /// The **side tabs** (the four icons at the window's left edge) have the
    /// keyboard. The arrows move a cursor between them, `Enter` selects the one the
    /// cursor is on, `Escape` gives the keyboard back. No key reaches the shell.
    SideTabs,
    /// The **side panel** under a side tab has the keyboard.
    ///
    /// The **Tunnels** and **Macros** tabs open a panel beside the strip, and the
    /// panel's own list and its own buttons were a mouse's business only: the
    /// strip took the keyboard and the panel took none of it. This variant is the
    /// panel's answer to "where does the keyboard go" — the same question
    /// [`Focus::Tree`] answers for the tree.
    ///
    /// The rules are the **pages**' rules: the panel's focused region takes the
    /// keys it needs — the **rows** take `Up`/`Down`, `Enter`, `F2` and `Delete`,
    /// the **buttons** take `Left`/`Right` and `Enter` — and `Tab` moves from one
    /// region to the next. `Escape` gives the keyboard back to the **side tabs**.
    ///
    /// **No key reaches the shell** while a panel has the keyboard: a panel is
    /// not a field a byte can fall through, and a stray `e` typed while a person
    /// was looking at the tunnels would start a tunnel nobody asked for.
    Panel,
    /// The **status strip** has the keyboard. Its cells are read-only facts: focus
    /// lands there and the accessibility tree says where it is, but nothing
    /// activates. `Escape` gives the keyboard back; no other key reaches the
    /// shell.
    Status,
    /// The **sidebar's filter** has the keyboard.
    ///
    /// The filter is a **field** — a value, a caret and a box at the top of
    /// the sidebar — and it owns **every** key while it has the keyboard: a
    /// letter typed into the filter never reaches the shell behind it, and
    /// `Esc` closes the filter and puts the tree back.
    ///
    /// It is a focus of its own and not [`Focus::Tree`] because the tree's
    /// rule is the opposite: a letter in the tree still reaches the shell.
    Filter,
    /// The **Settings page** has the keyboard.
    ///
    /// ## Not every key is the page's
    ///
    /// The page's **focused control** takes the keys it needs — the search field
    /// takes the printable keys while it has the caret, the list takes `Up`/`Down`/
    /// `Enter`, `Esc` leaves the field — and **every other key reaches the terminal
    /// behind it**. That is the session tree's own rule, and it is why this variant
    /// does not mean "every key belongs to the page": a page is not a keyboard
    /// trap.
    ///
    /// The page is a **tab** and not a modal sheet for the same reason: leaving the
    /// page is showing another tab, and the terminal behind it keeps running.
    Settings,
    /// The **Diagnostics page** has the keyboard.
    ///
    /// The same rule as the other pages' and for the same reason: the page's
    /// **focused region** takes the keys it needs, and **every other key
    /// reaches the terminal behind it**. A page is not a keyboard trap.
    Diagnostics,
    /// The **Commands page** has the keyboard.
    ///
    /// The same rule, for the same reason: the page's **focused region** takes
    /// the keys it needs, and **every other key reaches the terminal behind
    /// it**. A page is not a keyboard trap.
    Commands,
    /// The **Hosts page** has the keyboard.
    ///
    /// The same rule, for the same reason: the page's **focused region** takes
    /// the keys it needs, and **every other key reaches the terminal behind
    /// it**. A page is not a keyboard trap.
    Hosts,
    /// The **Keybindings page** has the keyboard.
    ///
    /// The same rule, for the same reason: the page's **focused region** takes
    /// the keys it needs, and **every other key reaches the terminal behind
    /// it**. A page is not a keyboard trap.
    Keybindings,
    /// The **Help page** has the keyboard.
    ///
    /// The same rule as the Settings page's, and for the same reason: the
    /// page's **search field** takes the printable keys while it has the
    /// caret, the **rows** take `Up`/`Down`, and **every other key reaches the
    /// terminal behind it**. A page is not a keyboard trap.
    Help,
    /// The **form page** has the keyboard.
    ///
    /// The same rule as every other page's, and for the same reason: the
    /// page's **focused row** takes the keys it needs, and **every other key
    /// reaches the terminal behind it**. A page is not a keyboard trap, and
    /// the terminal behind a page is still running.
    ///
    /// It is a focus of its own and not [`Focus::Modal`] because a modal
    /// **takes** the keyboard — it is a question the program cannot continue
    /// without — and a page does not.
    Form,
}
impl Focus {
    /// Whether this focus is a **page's**.
    ///
    /// The pages are the Settings, the Files, the Help, the Diagnostics, the
    /// Commands and the form page — and the Files page has no focus of its
    /// own, because the terminal behind it keeps the keyboard.
    ///
    /// The rule the pages share is **one**: a page has the keyboard while its
    /// own tab is the one showing, and gives it back the moment another tab
    /// is shown. So the question "is the keyboard a page's?" is the question
    /// "must the page give it back?" — and it is asked in **one** place
    /// ([`TerminalApp::note_active_tab`] and [`TerminalApp::select_tab`]), so
    /// a new page cannot forget the rule.
    pub fn is_a_page(&self) -> bool {
        matches!(
            self,
            Focus::Settings
                | Focus::Help
                | Focus::Diagnostics
                | Focus::Commands
                | Focus::Form
                | Focus::Hosts
                | Focus::Keybindings
        )
    }
}

/// The **side panel** a side tab shows.
///
/// The two panels this window draws beside the strip: the **Tunnels** panel
/// (the *Tools* tab) and the **Macros** panel (the *Macros* tab). The **tree**
/// and the **browser** are not panels of this kind — they have their own keys
/// and their own focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SidePanel {
    /// The **Tunnels** panel — the *Tools* side tab.
    Tunnels,
    /// The **Macros** panel — the *Macros* side tab.
    Macros,
}

/// How the open **panel** is shown.
///
/// ## The two containers
///
/// * a **sheet** — a floating panel over the window, with a scrim, that takes
///   the keyboard. Only a **question** may be one: a password, a passphrase, a
///   changed host key, closing with live sessions, an irreversible deletion,
///   and the per-session property sheet.
/// * a **page** — drawn **in the band**, over the terminal, which keeps
///   running. Everything else is a page, a dock or an inline row.
///
/// ## Why the content does not change
///
/// Because a migration is a change of **container**, never of **behaviour**: the panel's own model — its rows, its text, its
/// selection — is the page's content, and the content is the same model in
/// both containers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelContainer {
    /// A floating sheet over the window.
    Sheet,
    /// A page in the band, over the terminal.
    Page,
}

/// The **Diagnostics page**'s content, as the painter reads it.
///
/// A **projection** of the page's own model and not a second copy: the rows
/// are the findings, and the selection, the scroll and the region are the
/// page's. The window owns it for the length of one frame, and the painter
/// and the hit map read the **same** one.
pub struct DiagnosticsPageModel {
    /// The rows — the findings, projected.
    pub rows: Vec<chrome::ListRow>,
    /// How many of the rows are **findings**; the rows after them are facts
    /// about the window (the renderer's sentence) and not problems.
    pub findings: usize,
    /// The summary line — how many problems, and in which file.
    pub summary: String,
    /// The **chosen** row.
    pub selected: Option<usize>,
    /// The page's scroll — the first visible row.
    pub scroll: usize,
    /// The region the keyboard is in.
    pub region: crate::diagnostics_page::DiagnosticsRegion,
    /// The page's **empty** state — the clean-config sentence and its action.
    pub empty: Option<chrome::EmptyState>,
}

/// The **Commands page**'s content, as the painter reads it.
///
/// A **projection** of the page's own model and not a second copy: the rows
/// are the commands, and the selection and the scroll are the page's.
pub struct CommandsPageModel {
    /// The rows — the commands, projected.
    pub rows: Vec<chrome::ListRow>,
    /// The summary line — how many commands, and in which order.
    pub summary: String,
    /// The **chosen** row.
    pub selected: Option<usize>,
    /// The page's scroll — the first visible row.
    pub scroll: usize,
    /// The region the keyboard is in.
    pub region: crate::commands_page::CommandsRegion,
    /// The page's **empty** state — the sentence that says how to fill it.
    pub empty: Option<chrome::EmptyState>,
}

/// The **drag** of a row from one pane to the other.
///
/// The window's own drag: a press on a row starts it, the pointer moving
/// over the **other** pane is the drop target, and the release there plans
/// the transfer.
///
/// ## Why the drag is the **OS's** drag
///
/// The transfer it plans goes through the same rules a drop from the desktop
/// goes through ([`crate::drop_upload`]): the name is sanitised, the path is
/// one component, and nothing is ever built into a command line.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct FilesDrag {
    /// The pane the rows are in.
    pub(super) from: crate::transfer_queue::PaneSide,
    /// The dragged rows — `(name, is_folder)`: the whole **selection** when
    /// the press was on a selected row, else the pressed row alone.
    pub(super) rows: Vec<(String, bool)>,
    /// The pane the pointer is over — the drop target.
    ///
    /// `None` when the pointer is not over a pane at all, and the drag is
    /// then **not** a transfer.
    pub(super) over: Option<crate::transfer_queue::PaneSide>,
    /// The **folder row** of the other pane the pointer is over: the drop
    /// lands in that folder instead of the pane's current one.
    pub(super) over_folder: Option<String>,
    /// The row a plain press on a row of a multi-selection would select: the
    /// selection is kept for the drag, and narrowed to this row only when the
    /// press ends without one (the Explorer rule).
    pub(super) narrow_to: Option<usize>,
    /// Whether the pointer has left the pressed point — a press that never
    /// moved is a click and not a drag.
    pub(super) moved: bool,
    /// Where the press was.
    pub(super) at: (f32, f32),
}

/// What went wrong while building or running the terminal application.
#[derive(Debug)]
pub enum AppError {
    /// The window or the GPU surface could not be created.
    Window(crate::WindowError),
    /// The shell could not be started.
    Session(crate::session::SessionError),
}
impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AppError::Window(e) => write!(f, "the window failed: {e}"),
            AppError::Session(e) => write!(f, "the session failed: {e}"),
        }
    }
}
impl From<crate::WindowError> for AppError {
    fn from(e: crate::WindowError) -> Self {
        AppError::Window(e)
    }
}
impl From<crate::session::SessionError> for AppError {
    fn from(e: crate::session::SessionError) -> Self {
        AppError::Session(e)
    }
}
