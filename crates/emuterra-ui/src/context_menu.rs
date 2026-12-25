//! The terminal's context menu.
//!
//! ## Every item also has a key, and that is a **requirement**, not a convenience
//!
//! So each item here carries the key that does the same thing, the key is **printed in the
//! menu**, and both routes end in the same [`ContextAction`].
//!
//! ## Why the geometry is a free function
//!
//! Because the interesting part is not where the panel goes when there is room — it is where
//! it goes when there is not, and that is a fact a test can ask about without a display
//! server. A menu opened near the bottom-right corner must be **flipped**, and the first
//! version of this file would have drawn it off-screen with no way to tell, because "the
//! menu is off-screen" needs a screenshot to notice and "the menu's origin was clamped to
//! the window" is an assertion.
//!
//! ## `Hit::ContextItem` and the single source of geometry
//!
//! The rows come from the same [`menu_layout`] the painter uses, for the same reason
//! `chrome::hit_map` is the only place geometry is decided: a hit test and a painter that
//! compute their own rectangles agree until they do not, and then a person clicks a button
//! that is not there.
//!
//! ## One chord, one feature
//!
//! Every `key` below is **printed in the panel**, so it is a claim about what that chord
//! does.
//!
//! * With the menu open, the chord broadcast to every pane.
//!
//! *Broadcast* keeps `Ctrl+Shift+B`. *Mark Prompt* moves to `Ctrl+Shift+M`, which was free
//! in every bound key of the schema. *Split Here* has no key: both
//! split chords belong to the two split features.
//!
//! The rule the two fixes share is checked by
//! [`crate::app::menu_chord_conflicts`], which walks this table and asks what each printed
//! chord does with the menu closed.
//!
//! ## The *Paste* row's chord is the window's own
//!
//! `Ctrl+Shift+V` used to be a claim about a chord the window did not own: the row printed
//! it and the **menu** was the only way to reach it.

use crate::chrome::{Band, Measurer};

/// What an item of the design's table does.
///
/// One `Copy` and one `Paste` and not two of each: the menu and the keyboard both end here,
/// and a `CopyWithColour` reachable only from the menu is a behaviour with one entrance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContextAction {
    /// Copy the selection.
    Copy,
    /// Paste from the clipboard.
    Paste,
    /// Paste, converting what is on the clipboard (a URL, a file path) into text
    /// first.
    PasteImported,
    /// Copy the selection as HTML, so a browser keeps the colours.
    CopyAsHtml,
    /// Copy the selection with its colours.
    CopyWithColour,
    /// Copy the selection as plain text.
    CopyWithoutColour,
    SelectAll,
    SelectWord,
    SelectLine,
    SelectToLineStart,
    SelectToLineEnd,
    /// Clear the scrollback; the screen stays.
    ClearScrollback,
    /// The find bar.
    Find,
    /// Split the pane at the line the cursor is on.
    SplitHere,
    /// Split the pane side by side.
    SplitVertical,
    /// Split the pane one above the other.
    SplitHorizontal,
    /// Bring the **active tab** back to one pane — *Single terminal mode*.
    ///
    /// The only new behaviour of the toolbar *Split* button's menu: it closes every
    /// pane of the active tab except the focused one, through the ordinary
    /// [`crate::app::TerminalApp::close_pane`], so a tab that loses its last pane
    /// still goes the way every other close makes it go.
    SplitSingle,
    /// Turn the focused pane into the 2×2 grid — *4 terminals mode*.
    ///
    /// A row of the *Split* menu and not a second split path: it does what
    /// [`crate::app::Action::Quad`] and the *View* menu's row do.
    SplitFour,
    /// Add or remove the tab the menu was opened on from the broadcast's
    /// selection.
    TabBroadcast,
    /// Close the tab the menu was opened on.
    TabClose,
    /// Close every tab of the window; the window stays open.
    TabCloseAll,
    /// Reopen the most recently closed session tab.
    TabReopenClosed,
    /// Rename the tab whose menu is open.
    TabRename,
    /// Set or clear a semantic tab-strip accent.
    TabSetColor(Option<&'static str>),
    /// Open the tab's colour choices.
    TabColorMenu,
    /// Move the tab's pane into a **new window** of this process.
    TabMoveToNewWindow,
    /// The new pane of a split of an ssh pane is a local shell.
    SplitUseLocal,
    /// The new pane of a split of an ssh pane is a new session to the same host.
    SplitUseSameHost,
    /// Pick a bookmark or ssh alias; the split's new pane connects there.
    SplitBookmark,
    /// Start the tunnel the menu was opened on.
    TunnelStart,
    /// Stop the tunnel the menu was opened on.
    TunnelStop,
    /// Duplicate the tunnel the menu was opened on.
    TunnelDuplicate,
    /// Edit the tunnel the menu was opened on: the add form, prefilled.
    TunnelEdit,
    /// Delete the tunnel the menu was opened on (stopping it first).
    TunnelDelete,
    /// Play the macro the menu was opened on into the focused pane.
    MacroPlay,
    /// Edit the steps of the macro the menu was opened on.
    MacroEdit,
    /// Rename the macro the menu was opened on.
    MacroRename,
    /// Copy the macro the menu was opened on under a new name.
    MacroDuplicate,
    /// Export the macro the menu was opened on to a file.
    MacroExport,
    /// Delete the macro the menu was opened on, after asking.
    MacroDelete,
    /// Mark the **cursor's line** as a prompt.
    ///
    /// The mark is the **window's** own and **nothing** is sent: the row does
    /// not make the program print an escape sequence, and it does not make the
    /// program print anything at all.
    MarkPrompt,
    /// Move the pane into **another window** of this process.
    ///
    /// The row that opens the **Move to window…** panel: the other windows
    /// of the process, by their first tab's title, and *New window*.
    MoveToWindow,
    /// Open the **Syntax highlighting** submenu.
    ///
    /// A row that **opens** something rather than doing it, which is why it
    /// carries no key: the choices it offers are chosen with `Right`, `Up`,
    /// `Down` and `Enter` inside the submenu, and a chord printed beside the row
    /// would be a claim about a chord that does not exist.
    SyntaxHighlighting,
    /// Open the **editor** for a user's own syntax definition.
    ///
    /// A row of its own and not another row of the submenu, because it does
    /// not **choose** a definition: it edits one. The submenu answers "which
    /// definition is in force"; this answers "what does my definition say".
    SyntaxDefinitions,
    /// `F3`: put the last command **back** on the line.
    ///
    /// It does **not** run it: the text goes out **without** a line ending,
    /// and the person presses `Enter`.
    ReRunLast,
    /// **Ask the assistant about the selection** — open the AI palette.
    ///
    /// The row opens the **same** palette the `ai.palette_key` chord opens
    /// (`Ctrl+Shift+I`) and hands it the **selection** as its context. It is
    /// one row of a feature with one door: a second palette built here would
    /// be a second answer to "what does the assistant know about".
    AskAi,
    /// **Edit the host** — open the host's panel.
    ///
    /// It is a row of the **host** menu and not of the terminal's: the rows
    /// above act on the text in the pane, and this one acts on the host in the
    /// **sidebar**. The two menus are the same panel with different rows, and
    /// which one is open is decided by where the pointer was.
    EditHost,
    /// **Rotate the host's key** — the five steps, one by one.
    ///
    /// A row of the **host** menu, for the reason *Edit host…* is one: it acts
    /// on the host in the sidebar and on nothing in the pane.
    RotateKey,
    /// **Forget the host's saved password**.
    ///
    /// The same operation the host panel's *Forget* button does, and it goes
    /// through the same code: two ways of doing one thing is one way too many.
    ForgetPassword,
    /// **Open the host's files** — the Files tab, for that host.
    ///
    /// A row of the **host** menu, for the reason *Edit host…* is one: it acts
    /// on the host in the sidebar and on nothing in the pane. The row opens the
    /// **Files** surface — the tab the files live in — and starts the host
    /// connecting, so the files arrive with the session instead of after a
    /// second click.
    OpenFiles,
    /// **Install a key** on a host that uses a password.
    ///
    /// The host menu shows this **or** *Rotate key…*, never both: which one is
    /// a fact about the host — does it have a private key?
    InstallKey,
    /// **Rotate the keys of a folder's hosts**, one at a time — the folder
    /// menu's row when a host of the folder has a key.
    RotateFolder,
    /// **Install the folder's key** on its hosts, one at a time — the folder
    /// menu's row when no host of the folder has a key yet.
    InstallFolder,
    /// **The key a folder chose** for its hosts.
    FolderKey,
    /// **Server keys…** — the keys a host's account accepts (remote authorized
    /// keys).
    ServerKeys,
    /// **Server keys for this folder…** — the same, across a folder's hosts.
    ServerKeysFolder,
    // --- the tree's own rows --------------------
    //
    // The rows of the **session tree's** menu: what a person does to the tree
    // itself. They are here and not in `tree_menu.rs` because they are **rows
    /// of this widget** — the same look, the same keyboard and the same layer
    /// **New session…** — the Connect dialog, with *Save as bookmark* on.
    NewSession,
    /// **New folder…** — a folder that holds nothing yet.
    NewFolder,
    /// **Import from SSH config…** — the import checklist.
    ImportFromConfig,
    /// **Sort by: Manual order** — the person's own order.
    SortManual,
    /// **Sort by: Name A–Z**.
    SortName,
    /// **Sort by: Name Z–A**.
    SortNameDesc,
    /// **Sort by: Host**.
    SortHost,
    /// **New session in this folder…** — the Connect dialog, in this folder.
    NewSessionInFolder,
    /// **New subfolder…** — a folder inside this one.
    NewSubfolder,
    /// **Rename…** — the folder's name.
    RenameFolder,
    /// **Delete…** — the folder, when it holds nothing.
    DeleteFolder,
    /// **Connect** — open a session to this host.
    ConnectHost,
    /// **Duplicate** — a copy of this host, under another name.
    DuplicateHost,
    /// **Rename…** — the host's name.
    RenameHost,
    /// **Move to folder…** — the host's folder.
    MoveToFolder,
    /// **Delete…** — the host.
    DeleteHost,
    // --- the SFTP browser's own rows --------------------------
    //
    // The side tab is a **browser** and this is its complete surface: a
    // right-click on a row and on the empty space, with the operations the
    // pane's worker actually supports. They are rows of this widget — the same
    // look, the same keyboard and the same hit map as the terminal's menu —
    // and a second menu would be a second answer to "what does a menu look
    // like".
    /// Open a folder, or a file through the one opener.
    SftpOpen,
    /// Download the selection into the local pane's folder.
    SftpDownload,
    /// Upload the local pane's selection into the browser's folder.
    SftpUpload,
    /// Upload a folder (the OS's directory dialog) as a tree.
    SftpUploadFolder,
    /// Make a folder in the browser's current directory.
    SftpNewFolder,
    /// Rename the row under the cursor.
    SftpRename,
    /// Copy the selected file on the server under a new name.
    SftpDuplicate,
    /// Delete the selection.
    SftpDelete,
    /// The **rename** of the entry under the cursor on the **Files page**.
    ///
    /// The Files page's own action and not the browser's: the page has two
    /// panes and a **local** side, and the browser's *Rename* is about the
    /// server's rows.
    FilesRename,
    /// The **removal** of the entry under the cursor on the **Files page**,
    /// after the confirm panel asked.
    FilesDelete,
    /// One of the **Files page**'s own commands, from the pane's *More* menu.
    ///
    /// The Files page's toolbar is a row of **icons** and the commands that
    /// do not fit in the row live in the *More* menu — so the menu's rows are
    /// the page's own tools, and the answer is the same answer the toolbar's
    /// button gives.
    FilesTool(crate::chrome::FilesPageTool),
    /// Edit the row's permissions.
    SftpPermissions,
    /// Show the row's properties.
    SftpProperties,
    /// Put the row's full path on the clipboard.
    SftpCopyPath,
    /// Ask the server for the listing again.
    SftpRefresh,
    /// Go to the parent directory.
    SftpUp,
    /// Ask for a path to open.
    SftpGoTo,
}

impl ContextAction {
    /// Whether this item needs a selection to do anything.
    ///
    /// What the context menu **greys out**.
    ///
    /// **Only the copy rows**. The **selection** rows — *Select Word*, *Select Line*,
    /// *Select to Line Start* and *Select to Line End* — were here as well, and that was
    /// wrong: they **make** a selection, so with nothing selected they do exactly what
    /// their names say. Their chords (`Ctrl+Shift+Home`, `Ctrl+Shift+End`) were never bound
    /// to "nothing selected" either, and a row that is greyed out while its key works is a
    /// row that is wrong.
    pub fn needs_selection(self) -> bool {
        matches!(
            self,
            ContextAction::Copy
                | ContextAction::CopyAsHtml
                | ContextAction::CopyWithColour
                | ContextAction::CopyWithoutColour
        )
    }

    /// Whether this item puts something on the clipboard.
    pub fn writes_clipboard(self) -> bool {
        matches!(
            self,
            ContextAction::Copy
                | ContextAction::CopyAsHtml
                | ContextAction::CopyWithColour
                | ContextAction::CopyWithoutColour
        )
    }
}

/// One row of the menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextItem {
    /// The **catalogue key** of what the row says.
    ///
    /// The tables are `const`, so they cannot call `tr!`: the macro reads the
    /// global translator, and a `const` runs before there is one. A row
    /// therefore holds the key — its **durable name** — and the painter reads
    /// the sentence out of the catalogue (`context.copy` in
    /// `assets/i18n/en.ftl` and in every other catalogue). One home for the
    /// English text: the English catalogue.
    pub label_key: &'static str,
    /// The key that does the same thing, **printed in the menu**.
    pub key: Option<&'static str>,
    /// The **catalogue key** of the words the row prints in the key column when
    /// the column carries a person's words and not a chord.
    ///
    /// Two rows print a **mouse gesture** — *double click*, *triple click* — and
    /// those are English words in a column a person reads, so they are the
    /// catalogue's and not the table's. The table holds the key, the way
    /// [`ContextItem::label_key`] holds one, and the painter reads the words
    /// (`context.select-word.hint`).
    ///
    /// `None` for every row that prints a **chord**: a chord is a sequence of
    /// key names and it is the person's own binding, so it is not a sentence
    /// the catalogue has to hold.
    pub hint_key: Option<&'static str>,
    /// The **catalogue key** of the words the row prints in the key column
    /// **when it is disabled** — the reason it cannot be pressed.
    ///
    /// ## Why the reason is **here** and not in the window
    ///
    /// Because the reason is a property of the **row** ("*Move to window…*
    /// needs another window") and the **window** decides whether the row is
    /// disabled (this process has no other window). The window cannot say
    /// *why* — it only knows *that* — and the table knows *why* without
    /// knowing *whether*.
    ///
    /// `None` for every row that has no reason of its own: a row that needs a
    /// selection says nothing in the column, and only this row says why.
    pub disabled_hint_key: Option<&'static str>,
    pub action: ContextAction,
    /// The **phase that builds this row**, when it is not built yet.
    ///
    /// **No row names one today.** It stays because the widget's rule is the
    /// field and not the table — a future row that is drawn before it works
    /// carries its reason here, and the status strip says it.
    ///
    /// It is **beside** the key and not in it: a row that has a chord prints
    /// the chord, and the reason is what the status strip says when the row
    /// is chosen. A row with **neither** prints the reason in the chord's
    /// column, because there is nothing else to put there.
    pub phase: Option<&'static str>,
    /// Whether the row reserves the **marker column** — the tick beside a
    /// toggle.
    ///
    /// The **capacity** and not the state, for the reason
    /// [`MenuRow::has_marker`] gives: the column is reserved whether or not the
    /// toggle is on, or a menu whose first tick appeared would push every label
    /// right. The state is [`crate::chrome::ContextMenuState::checked_rows`],
    /// because it is a fact about the window and not about the table.
    pub marker: bool,
    /// Whether a **group separator** stands above this row.
    ///
    /// Row-model data and not a painter's special case: this table already has
    /// groups — the clipboard rows, the selection rows, the splits, the syntax
    /// rows — and the separator is where the group changes.
    ///
    /// This is the **authored** boundary: the table may say a group starts where
    /// the merge rule says it does not, and the rows the window draws are
    /// `merged`'s. A rule whose group **above** holds one row is not a boundary.
    pub separator_before: bool,
    /// Whether the row **opens a submenu** — *Syntax highlighting* is the one.
    /// It is drawn with a chevron in the hint column, because the row has no
    /// chord and a chevron is how every menu says "there is more".
    pub opens_submenu: bool,
    /// The letter this row answers to **while its menu is open**, or `None` when
    /// it has none.
    ///
    /// **Stated by the table**, not computed at paint time, for the reason
    /// [`crate::menu_bar::MenuBarEntry::mnemonic`] gives. Within one table the
    /// first letter of a label that no earlier row took is the rule; a row that
    /// has no free letter keeps `None` rather than a second row's letter.
    pub mnemonic: Option<char>,
}

impl ContextItem {
    /// A row with a chord.
    const fn with_chord(
        label_key: &'static str,
        key: &'static str,
        action: ContextAction,
    ) -> ContextItem {
        ContextItem {
            label_key,
            key: Some(key),
            hint_key: None,
            disabled_hint_key: None,
            action,
            phase: None,
            marker: false,
            separator_before: false,
            opens_submenu: false,
            mnemonic: None,
        }
    }

    /// A row whose key column carries a person's **words** — a mouse gesture —
    /// and not a chord.
    ///
    /// The two rows that print a gesture (*Select Word*, *Select Line*) are the
    /// reason: *double click* and *triple click* are English words in a column
    /// a person reads, so the catalogue holds them and the table holds their
    /// keys (`context.select-word.hint`).
    const fn with_hint(
        label_key: &'static str,
        hint_key: &'static str,
        action: ContextAction,
    ) -> ContextItem {
        ContextItem {
            label_key,
            key: None,
            hint_key: Some(hint_key),
            disabled_hint_key: None,
            action,
            phase: None,
            marker: false,
            separator_before: false,
            opens_submenu: false,
            mnemonic: None,
        }
    }

    /// A row with **no** chord, which is a different thing from a row with an
    /// empty one.
    const fn without_chord(label_key: &'static str, action: ContextAction) -> ContextItem {
        ContextItem {
            label_key,
            key: None,
            hint_key: None,
            disabled_hint_key: None,
            action,
            phase: None,
            marker: false,
            separator_before: false,
            opens_submenu: false,
            mnemonic: None,
        }
    }

    /// The same row, reserving the **marker column** — a toggle.
    const fn marked(self) -> ContextItem {
        ContextItem {
            label_key: self.label_key,
            key: self.key,
            hint_key: self.hint_key,
            disabled_hint_key: self.disabled_hint_key,
            action: self.action,
            phase: self.phase,
            marker: true,
            separator_before: self.separator_before,
            opens_submenu: self.opens_submenu,
            mnemonic: self.mnemonic,
        }
    }

    /// The same row, with a **group separator** above it.
    ///
    /// This is where a group is **authored**. Whether the rule is drawn is the
    /// merge rule's answer (`merged`): a rule whose group above holds one row is
    /// not a boundary.
    const fn after_rule(self) -> ContextItem {
        ContextItem {
            label_key: self.label_key,
            key: self.key,
            hint_key: self.hint_key,
            disabled_hint_key: self.disabled_hint_key,
            action: self.action,
            phase: self.phase,
            marker: self.marker,
            separator_before: true,
            opens_submenu: self.opens_submenu,
            mnemonic: self.mnemonic,
        }
    }

    /// The same row, drawn with a **chevron** because it opens a submenu.
    const fn with_submenu(self) -> ContextItem {
        ContextItem {
            label_key: self.label_key,
            key: self.key,
            hint_key: self.hint_key,
            disabled_hint_key: self.disabled_hint_key,
            action: self.action,
            phase: self.phase,
            marker: self.marker,
            separator_before: self.separator_before,
            opens_submenu: true,
            mnemonic: self.mnemonic,
        }
    }

    /// The same row, answering to `letter` while the menu is open.
    const fn with_mnemonic(self, letter: char) -> ContextItem {
        ContextItem {
            label_key: self.label_key,
            key: self.key,
            hint_key: self.hint_key,
            disabled_hint_key: self.disabled_hint_key,
            action: self.action,
            phase: self.phase,
            marker: self.marker,
            separator_before: self.separator_before,
            opens_submenu: self.opens_submenu,
            mnemonic: Some(letter),
        }
    }

    /// The same row, with the words it prints in the key column **when it is
    /// disabled** — the reason it cannot be pressed.
    const fn with_disabled_hint(self, key: &'static str) -> ContextItem {
        ContextItem {
            label_key: self.label_key,
            key: self.key,
            hint_key: self.hint_key,
            disabled_hint_key: Some(key),
            action: self.action,
            phase: self.phase,
            marker: self.marker,
            separator_before: self.separator_before,
            opens_submenu: self.opens_submenu,
            mnemonic: self.mnemonic,
        }
    }

    /// Whether the row is **built** — that is, whether it does anything.
    ///
    /// A row that names a phase is not built, and the status strip says so
    /// when it is chosen.
    pub fn is_built(&self) -> bool {
        self.phase.is_none()
    }
}

/// The design's table, in its order.
///
/// Transcribed, not invented — including which items have **no** key, because that is what
/// the `—` column means and a menu that gave them all a key would be claiming
/// shortcuts that do not exist.
const ITEMS_BOUNDARIES: [ContextItem; 21] = [
    ContextItem::with_chord("context.copy", "ctrl+shift+c", ContextAction::Copy).with_mnemonic('C'),
    ContextItem::with_chord("context.paste", "ctrl+shift+v", ContextAction::Paste)
        .with_mnemonic('P'),
    ContextItem::without_chord("context.paste-and-import", ContextAction::PasteImported)
        .with_mnemonic('a'),
    // --- the selection ------------------------------
    ContextItem::with_chord(
        "context.select-all",
        "ctrl+shift+a",
        ContextAction::SelectAll,
    )
    .after_rule()
    .with_mnemonic('S'),
    ContextItem::with_hint(
        "context.select-word",
        "context.select-word.hint",
        ContextAction::SelectWord,
    )
    .with_mnemonic('e'),
    ContextItem::with_hint(
        "context.select-line",
        "context.select-line.hint",
        ContextAction::SelectLine,
    )
    .with_mnemonic('l'),
    ContextItem::with_chord(
        "context.select-to-line-start",
        "ctrl+shift+home",
        ContextAction::SelectToLineStart,
    )
    .with_mnemonic('t'),
    ContextItem::with_chord(
        "context.select-to-line-end",
        "ctrl+shift+end",
        ContextAction::SelectToLineEnd,
    )
    .with_mnemonic('o'),
    // --- what happens to the screen ----------------------------------------
    ContextItem::without_chord("context.copy-as-html", ContextAction::CopyAsHtml)
        .after_rule()
        .with_mnemonic('y'),
    ContextItem::with_chord(
        "context.clear-scrollback-and-screen",
        "ctrl+shift+l",
        ContextAction::ClearScrollback,
    )
    .with_mnemonic('r'),
    ContextItem::with_chord("context.find", "ctrl+shift+f", ContextAction::Find).with_mnemonic('F'),
    // The row is **built** — it cuts the pane under the pointer along its longer side — so
    // it carries no "not built" note.
    ContextItem::without_chord("context.split-here", ContextAction::SplitHere)
        .after_rule()
        .with_mnemonic('i'),
    ContextItem::without_chord("context.split-vertically", ContextAction::SplitVertical)
        .with_mnemonic('v'),
    ContextItem::without_chord("context.split-horizontally", ContextAction::SplitHorizontal)
        .with_mnemonic('h'),
    // It is the window's own mark, so a shell without the integration still
    // gets prompt jumps.
    //
    // The doc it carried until then ("Emit OSC 133 'prompt start'") was
    // **wrong**: the row does not make the program print an escape sequence,
    // and a row whose name says otherwise is a row that lies about what it
    // does.
    ContextItem::with_chord(
        "context.mark-prompt",
        "ctrl+shift+m",
        ContextAction::MarkPrompt,
    )
    .after_rule()
    .with_mnemonic('M'),
    // The **Syntax highlighting** submenu. The row carries **no key**, and that is
    // the point: the choices live in the submenu and are made with
    // `Right`/`Up`/`Down`/`Enter`, so a chord printed here would be a claim about a
    // chord that does not exist — which is the same rule that moved *Mark Prompt*
    // off `Ctrl+Shift+B` and *Split Here* off `Ctrl+Shift+E`.
    //
    // It is the one row that **opens a submenu**, and the chevron in the hint
    // column says so. It is row-model data (`opens_submenu`) and not a painter's
    // special case, so the menu bar and the submenu get the same treatment from the
    // same corpus.
    ContextItem::without_chord(
        "context.syntax-highlighting",
        ContextAction::SyntaxHighlighting,
    )
    .with_submenu()
    .with_mnemonic('n'),
    // The **editor** for a user's own definition. It carries no key for the same
    // reason the submenu's row does — the choices are made inside the panel,
    // with the keyboard, and a chord printed here would be a claim about a chord
    // that does not exist.
    ContextItem::without_chord(
        "context.syntax-definitions",
        ContextAction::SyntaxDefinitions,
    )
    .with_mnemonic('x'),
    ContextItem::with_chord(
        "context.re-run-last-command",
        "f3",
        ContextAction::ReRunLast,
    )
    .after_rule()
    .with_mnemonic('u'),
    // The row is **built** — it opens the AI palette with the **selection**
    // as its context.
    //
    // It prints `Ctrl+Shift+I` because the window **binds** it — the row and
    // the chord are one feature, and it is why the row is reached through the
    // same door.
    ContextItem::with_chord("context.ask-ai", "ctrl+shift+i", ContextAction::AskAi)
        .with_mnemonic('k'),
    ContextItem::without_chord("context.copy-with-colours", ContextAction::CopyWithColour)
        .with_mnemonic('w'),
    // *Move to window…* — the row that opens the panel with the **other
    // windows** of the process.
    //
    // It carries **no key**, for the reason the submenu's rows do: the choices
    // are made inside the panel, and the chord that moves a pane into a new
    // window (`Ctrl+Shift+D`) is the **detach**'s own — a chord printed here
    // would be a claim about a chord that does something else.
    //
    // The **reason** it cannot be pressed: this process has no other window,
    // and a panel that lists none is a panel a person opened to find nothing.
    // The row says so in its own column instead of opening it.
    ContextItem::without_chord("context.move-to-window", ContextAction::MoveToWindow)
        .with_mnemonic('d')
        .with_disabled_hint("context.move-to-window.disabled"),
];

/// The rows of the design's table that the window draws: the boundaries above
/// with the **merge rule** applied (`merged`).
pub const ITEMS: [ContextItem; 21] = merged(ITEMS_BOUNDARIES);

/// The rows of the **host** menu — the one that opens over a host in the
/// sidebar.
///
/// ## Why a second table and not a row at the bottom of the first
///
/// A menu that offered "Copy" over a host would offer an action that has
/// nothing to do with what was clicked, and a menu that offered *Edit host…*
/// over the terminal would offer a host to edit when there is none.
///
/// It began as **three** rows: the host's panel, the key rotation and the
/// forgetting of the saved password — all three about the host in the
/// **sidebar** and about nothing in the pane.
const HOST_ITEMS_BOUNDARIES: [ContextItem; 10] = [
    ContextItem::without_chord("context.connect", ContextAction::ConnectHost).with_mnemonic('C'),
    // **One** editor of a host: the session's property sheet, named as every
    // desktop names it. *Connection settings…* opened a second, shorter editor
    // of the same host — the *New session* form — and two rows that both edit
    // one thing are a choice nobody can make.
    ContextItem::without_chord("context.edit-host", ContextAction::EditHost)
        .after_rule()
        .with_mnemonic('E'),
    ContextItem::without_chord("context.duplicate", ContextAction::DuplicateHost)
        .with_mnemonic('D'),
    ContextItem::without_chord("context.rename", ContextAction::RenameHost).with_mnemonic('R'),
    ContextItem::without_chord("context.move-to-folder", ContextAction::MoveToFolder)
        .with_mnemonic('M'),
    ContextItem::without_chord("context.delete", ContextAction::DeleteHost)
        .after_rule()
        .with_mnemonic('l'),
    ContextItem::without_chord("context.open-files", ContextAction::OpenFiles).with_mnemonic('O'),
    ContextItem::without_chord("context.rotate-key", ContextAction::RotateKey).with_mnemonic('t'),
    ContextItem::without_chord("context.remote-keys", ContextAction::ServerKeys).with_mnemonic('S'),
    ContextItem::without_chord("context.forget-password", ContextAction::ForgetPassword)
        .with_mnemonic('F'),
];

/// The host menu the window draws: the boundaries above with the **merge rule**
/// applied (`merged`). The group above *Edit host…* is one row, so that rule is
/// not drawn; the group above *Delete…* holds four, so it is.
pub const HOST_ITEMS: [ContextItem; 10] = merged(HOST_ITEMS_BOUNDARIES);

/// The host menu of a host with **no** private key: the same rows, with
/// *Install key…* where *Rotate key…* is — never both, because there is no key
/// to rotate and a host with a key is refused an install.
const HOST_ITEMS_NO_KEY_BOUNDARIES: [ContextItem; 10] = [
    ContextItem::without_chord("context.connect", ContextAction::ConnectHost).with_mnemonic('C'),
    // **One** editor of a host: the session's property sheet, named as every
    // desktop names it. *Connection settings…* opened a second, shorter editor
    // of the same host — the *New session* form — and two rows that both edit
    // one thing are a choice nobody can make.
    ContextItem::without_chord("context.edit-host", ContextAction::EditHost)
        .after_rule()
        .with_mnemonic('E'),
    ContextItem::without_chord("context.duplicate", ContextAction::DuplicateHost)
        .with_mnemonic('D'),
    ContextItem::without_chord("context.rename", ContextAction::RenameHost).with_mnemonic('R'),
    ContextItem::without_chord("context.move-to-folder", ContextAction::MoveToFolder)
        .with_mnemonic('M'),
    ContextItem::without_chord("context.delete", ContextAction::DeleteHost)
        .after_rule()
        .with_mnemonic('l'),
    ContextItem::without_chord("context.open-files", ContextAction::OpenFiles).with_mnemonic('O'),
    ContextItem::without_chord("context.install-key", ContextAction::InstallKey).with_mnemonic('I'),
    ContextItem::without_chord("context.remote-keys", ContextAction::ServerKeys).with_mnemonic('S'),
    ContextItem::without_chord("context.forget-password", ContextAction::ForgetPassword)
        .with_mnemonic('F'),
];

/// The no-key host menu the window draws: the boundaries above with the
/// **merge rule** applied (`merged`).
pub const HOST_ITEMS_NO_KEY: [ContextItem; 10] = merged(HOST_ITEMS_NO_KEY_BOUNDARIES);

/// The **folder** menu when a host of the folder has a key, with the rows
/// added.
const FOLDER_ITEMS_ROTATE_BOUNDARIES: [ContextItem; 7] = [
    ContextItem::without_chord(
        "context.new-session-in-this-folder",
        ContextAction::NewSessionInFolder,
    )
    .with_mnemonic('N'),
    ContextItem::without_chord("context.new-subfolder", ContextAction::NewSubfolder)
        .with_mnemonic('e'),
    ContextItem::without_chord("context.rename", ContextAction::RenameFolder)
        .after_rule()
        .with_mnemonic('R'),
    ContextItem::without_chord("context.delete", ContextAction::DeleteFolder).with_mnemonic('D'),
    ContextItem::without_chord("context.rotate-keys-in-group", ContextAction::RotateFolder)
        .after_rule()
        .with_mnemonic('o'),
    ContextItem::without_chord("context.folder-key", ContextAction::FolderKey).with_mnemonic('F'),
    ContextItem::without_chord(
        "context.remote-keys-folder",
        ContextAction::ServerKeysFolder,
    )
    .with_mnemonic('S'),
];

/// The folder menu the window draws: the boundaries above with the **merge
/// rule** applied (`merged`).
pub const FOLDER_ITEMS_ROTATE: [ContextItem; 7] = merged(FOLDER_ITEMS_ROTATE_BOUNDARIES);

/// The **folder** menu when no host of the folder has a key yet.
const FOLDER_ITEMS_INSTALL_BOUNDARIES: [ContextItem; 7] = [
    ContextItem::without_chord(
        "context.new-session-in-this-folder",
        ContextAction::NewSessionInFolder,
    )
    .with_mnemonic('N'),
    ContextItem::without_chord("context.new-subfolder", ContextAction::NewSubfolder)
        .with_mnemonic('e'),
    ContextItem::without_chord("context.rename", ContextAction::RenameFolder)
        .after_rule()
        .with_mnemonic('R'),
    ContextItem::without_chord("context.delete", ContextAction::DeleteFolder).with_mnemonic('D'),
    ContextItem::without_chord("context.install-key-in-group", ContextAction::InstallFolder)
        .after_rule()
        .with_mnemonic('I'),
    ContextItem::without_chord("context.folder-key", ContextAction::FolderKey).with_mnemonic('F'),
    ContextItem::without_chord(
        "context.remote-keys-folder",
        ContextAction::ServerKeysFolder,
    )
    .with_mnemonic('S'),
];

/// The keyless folder menu the window draws: the boundaries above with the
/// **merge rule** applied (`merged`).
pub const FOLDER_ITEMS_INSTALL: [ContextItem; 7] = merged(FOLDER_ITEMS_INSTALL_BOUNDARIES);

/// The rows of the menu that opens over the **empty space** of the sidebar.
///
/// It is the menu a person opens when they want to **add** something and the
/// tree has nothing to right-click: the three ways in — a new session, a new
/// folder, and the hosts of the ssh config.
const TREE_EMPTY_ITEMS_BOUNDARIES: [ContextItem; 7] = [
    ContextItem::without_chord("context.new-session", ContextAction::NewSession).with_mnemonic('N'),
    ContextItem::without_chord("context.new-folder", ContextAction::NewFolder).with_mnemonic('e'),
    ContextItem::without_chord(
        "context.import-from-ssh-config",
        ContextAction::ImportFromConfig,
    )
    .with_mnemonic('I'),
    // The tree's order: four choices, one ticked — the marker column is
    // reserved by every row so the tick never pushes a label.
    ContextItem::without_chord("context.sort-manual", ContextAction::SortManual)
        .marked()
        .after_rule()
        .with_mnemonic('S'),
    ContextItem::without_chord("context.sort-name", ContextAction::SortName)
        .marked()
        .with_mnemonic('o'),
    ContextItem::without_chord("context.sort-name-desc", ContextAction::SortNameDesc)
        .marked()
        .with_mnemonic('r'),
    ContextItem::without_chord("context.sort-host", ContextAction::SortHost)
        .marked()
        .with_mnemonic('t'),
];

/// The empty-space menu of the tree that the window draws: the boundaries above
/// with the **merge rule** applied (`merged`).
pub const TREE_EMPTY_ITEMS: [ContextItem; 7] = merged(TREE_EMPTY_ITEMS_BOUNDARIES);

/// The browser's menu on a **row**.
///
/// Every row here is supported by the pane's own worker or by the operations
/// the Files tab already has: nothing in this list is a dead row. The chord
/// column is empty because none of them has a default binding of its own; the
/// browser's keys (`Ctrl+A`, `Ctrl+L`, `Backspace`, the refresh and `Enter`)
/// are printed in the help and in the guide, not repeated here.
const SFTP_ROW_ITEMS_BOUNDARIES: [ContextItem; 13] = [
    ContextItem::without_chord("context.open", ContextAction::SftpOpen).with_mnemonic('O'),
    ContextItem::without_chord("context.download", ContextAction::SftpDownload).with_mnemonic('D'),
    ContextItem::without_chord("context.upload", ContextAction::SftpUpload).with_mnemonic('U'),
    ContextItem::without_chord("context.upload-folder", ContextAction::SftpUploadFolder)
        .with_mnemonic('p'),
    ContextItem::without_chord("context.new-folder", ContextAction::SftpNewFolder)
        .after_rule()
        .with_mnemonic('N'),
    ContextItem::without_chord("context.rename", ContextAction::SftpRename).with_mnemonic('R'),
    ContextItem::without_chord("context.delete", ContextAction::SftpDelete).with_mnemonic('e'),
    ContextItem::without_chord("context.permissions", ContextAction::SftpPermissions)
        .with_mnemonic('m'),
    ContextItem::without_chord("context.properties", ContextAction::SftpProperties)
        .with_mnemonic('t'),
    ContextItem::without_chord("context.copy-path", ContextAction::SftpCopyPath)
        .after_rule()
        .with_mnemonic('C'),
    ContextItem::without_chord("context.go-to", ContextAction::SftpGoTo).with_mnemonic('G'),
    ContextItem::without_chord("context.refresh", ContextAction::SftpRefresh)
        .after_rule()
        .with_mnemonic('f'),
    // **No letter.** `U` and `p` are both taken by rows above (`Upload…` and
    // `Upload folder…`), and the label has no other letter. A second row's letter
    // would make one key reach two rows.
    ContextItem::without_chord("context.up", ContextAction::SftpUp),
];

/// The browser's row menu that the window draws: the boundaries above with the
/// **merge rule** applied (`merged`).
pub const SFTP_ROW_ITEMS: [ContextItem; 13] = merged(SFTP_ROW_ITEMS_BOUNDARIES);

/// The **Files page**'s menu on a row: the two actions the page has.
///
/// The **rename** and the **removal**.
const FILES_ROW_ITEMS_BOUNDARIES: [ContextItem; 2] = [
    ContextItem::without_chord("context.rename", ContextAction::FilesRename).with_mnemonic('R'),
    ContextItem::without_chord("context.delete", ContextAction::FilesDelete).with_mnemonic('e'),
];

/// The **Files page**'s row menu, with the merge rule applied.
pub const FILES_ROW_ITEMS: [ContextItem; 2] = merged(FILES_ROW_ITEMS_BOUNDARIES);

/// The Files page's **More** menu — the commands of the pane that do not fit
/// in its row.
///
/// The **local** pane's menu holds the **download** (the direction the local
/// pane does not send) and the **remote** pane's holds the **upload** — and
/// the rest is the same list in the same order, so the two menus are the same
/// menu with one row changed.
const FILES_MORE_LOCAL_BOUNDARIES: [ContextItem; 8] = [
    ContextItem::without_chord(
        "context.download",
        ContextAction::FilesTool(crate::chrome::FilesPageTool::Download),
    )
    .with_mnemonic('D'),
    ContextItem::without_chord(
        "context.upload-folder",
        ContextAction::FilesTool(crate::chrome::FilesPageTool::UploadFolder),
    )
    .with_mnemonic('p'),
    ContextItem::without_chord(
        "transfer-queue.copy",
        ContextAction::FilesTool(crate::chrome::FilesPageTool::Copy),
    )
    .with_mnemonic('C'),
    ContextItem::without_chord(
        "transfer-queue.move",
        ContextAction::FilesTool(crate::chrome::FilesPageTool::Move),
    )
    .with_mnemonic('M'),
    ContextItem::without_chord(
        "transfer-queue.sync",
        ContextAction::FilesTool(crate::chrome::FilesPageTool::Sync),
    )
    .with_mnemonic('S'),
    ContextItem::without_chord(
        "transfer-queue.properties",
        ContextAction::FilesTool(crate::chrome::FilesPageTool::Properties),
    )
    .with_mnemonic('t'),
    ContextItem::without_chord(
        "transfer-queue.permissions",
        ContextAction::FilesTool(crate::chrome::FilesPageTool::Permissions),
    )
    .with_mnemonic('m'),
    ContextItem::without_chord(
        "transfer-queue.edit",
        ContextAction::FilesTool(crate::chrome::FilesPageTool::Edit),
    )
    .with_mnemonic('E'),
];

/// The Files page's **More** menu for the **local** pane.
pub const FILES_MORE_LOCAL_ITEMS: [ContextItem; 8] = merged(FILES_MORE_LOCAL_BOUNDARIES);

/// The Files page's **More** menu for the **remote** pane — the same menu with
/// the **upload** in place of the download.
const FILES_MORE_REMOTE_BOUNDARIES: [ContextItem; 8] = [
    ContextItem::without_chord(
        "context.upload",
        ContextAction::FilesTool(crate::chrome::FilesPageTool::Upload),
    )
    .with_mnemonic('U'),
    ContextItem::without_chord(
        "context.upload-folder",
        ContextAction::FilesTool(crate::chrome::FilesPageTool::UploadFolder),
    )
    .with_mnemonic('p'),
    ContextItem::without_chord(
        "transfer-queue.copy",
        ContextAction::FilesTool(crate::chrome::FilesPageTool::Copy),
    )
    .with_mnemonic('C'),
    ContextItem::without_chord(
        "transfer-queue.move",
        ContextAction::FilesTool(crate::chrome::FilesPageTool::Move),
    )
    .with_mnemonic('M'),
    ContextItem::without_chord(
        "transfer-queue.sync",
        ContextAction::FilesTool(crate::chrome::FilesPageTool::Sync),
    )
    .with_mnemonic('S'),
    ContextItem::without_chord(
        "transfer-queue.properties",
        ContextAction::FilesTool(crate::chrome::FilesPageTool::Properties),
    )
    .with_mnemonic('t'),
    ContextItem::without_chord(
        "transfer-queue.permissions",
        ContextAction::FilesTool(crate::chrome::FilesPageTool::Permissions),
    )
    .with_mnemonic('m'),
    ContextItem::without_chord(
        "transfer-queue.edit",
        ContextAction::FilesTool(crate::chrome::FilesPageTool::Edit),
    )
    .with_mnemonic('E'),
];

/// The Files page's **More** menu for the **remote** pane.
pub const FILES_MORE_REMOTE_ITEMS: [ContextItem; 8] = merged(FILES_MORE_REMOTE_BOUNDARIES);

/// The browser's menu on a **single file** row: the row menu with *Duplicate…*
/// after *Rename…* — a folder or a multi-selection has no such row, and a
/// row that cannot act is left out.
const SFTP_FILE_ROW_ITEMS_BOUNDARIES: [ContextItem; 14] = [
    ContextItem::without_chord("context.open", ContextAction::SftpOpen).with_mnemonic('O'),
    ContextItem::without_chord("context.download", ContextAction::SftpDownload).with_mnemonic('D'),
    ContextItem::without_chord("context.upload", ContextAction::SftpUpload).with_mnemonic('U'),
    ContextItem::without_chord("context.upload-folder", ContextAction::SftpUploadFolder)
        .with_mnemonic('p'),
    ContextItem::without_chord("context.new-folder", ContextAction::SftpNewFolder)
        .after_rule()
        .with_mnemonic('N'),
    ContextItem::without_chord("context.rename", ContextAction::SftpRename).with_mnemonic('R'),
    ContextItem::without_chord("context.sftp-duplicate", ContextAction::SftpDuplicate)
        .with_mnemonic('l'),
    ContextItem::without_chord("context.delete", ContextAction::SftpDelete).with_mnemonic('e'),
    ContextItem::without_chord("context.permissions", ContextAction::SftpPermissions)
        .with_mnemonic('m'),
    ContextItem::without_chord("context.properties", ContextAction::SftpProperties)
        .with_mnemonic('t'),
    ContextItem::without_chord("context.copy-path", ContextAction::SftpCopyPath)
        .after_rule()
        .with_mnemonic('C'),
    ContextItem::without_chord("context.go-to", ContextAction::SftpGoTo).with_mnemonic('G'),
    ContextItem::without_chord("context.refresh", ContextAction::SftpRefresh)
        .after_rule()
        .with_mnemonic('f'),
    // **No letter.** `U` and `p` are both taken by rows above (`Upload…` and
    // `Upload folder…`), and the label has no other letter. A second row's letter
    // would make one key reach two rows.
    ContextItem::without_chord("context.up", ContextAction::SftpUp),
];

/// The browser's row menu that the window draws: the boundaries above with the
/// **merge rule** applied (`merged`).
pub const SFTP_FILE_ROW_ITEMS: [ContextItem; 14] = merged(SFTP_FILE_ROW_ITEMS_BOUNDARIES);

/// The browser's menu on the **empty space**.
///
/// The rows that need a row to act on.
const SFTP_EMPTY_ITEMS_BOUNDARIES: [ContextItem; 6] = [
    ContextItem::without_chord("context.upload", ContextAction::SftpUpload).with_mnemonic('U'),
    ContextItem::without_chord("context.upload-folder", ContextAction::SftpUploadFolder)
        .with_mnemonic('p'),
    ContextItem::without_chord("context.new-folder", ContextAction::SftpNewFolder)
        .with_mnemonic('N'),
    ContextItem::without_chord("context.go-to", ContextAction::SftpGoTo)
        .after_rule()
        .with_mnemonic('G'),
    ContextItem::without_chord("context.refresh", ContextAction::SftpRefresh).with_mnemonic('R'),
    // **No letter.** `U` and `p` are taken by `Upload…` and `Upload folder…`.
    ContextItem::without_chord("context.up", ContextAction::SftpUp),
];

/// The browser's empty-space menu that the window draws: the boundaries above
/// with the **merge rule** applied (`merged`).
pub const SFTP_EMPTY_ITEMS: [ContextItem; 6] = merged(SFTP_EMPTY_ITEMS_BOUNDARIES);

/// The **tab's** menu, opened by a right click on a session tab.
///
/// The session-tab actions: broadcast selection, moving the tab to a new window,
/// reopening the most recently closed tab, closing the current tab and closing them all. The first row is a
/// **toggle** and reserves the marker column; whether it is on is the window's
/// state (`ContextMenuState::checked_rows`), not this table's.
///
/// *Close other tabs* is **not** here: the tab close path does not offer it (a tab
/// is closed whole through [`crate::app::TerminalApp::close_pane`] and there is no
/// "close the others" rule to reach), and a menu row with no behaviour is the dead
/// row this project removes.
const TAB_ITEMS_BOUNDARIES: [ContextItem; 7] = [
    ContextItem::without_chord("context.broadcast-to-this-tab", ContextAction::TabBroadcast)
        .marked()
        .with_mnemonic('B'),
    ContextItem::without_chord(
        "context.tab-move-to-new-window",
        ContextAction::TabMoveToNewWindow,
    )
    .with_mnemonic('M'),
    ContextItem::without_chord("context.reopen-closed-tab", ContextAction::TabReopenClosed)
        .with_mnemonic('R'),
    ContextItem::without_chord("context.rename-tab", ContextAction::TabRename)
        .after_rule()
        .with_mnemonic('e'),
    ContextItem::without_chord("context.tab-colour", ContextAction::TabColorMenu)
        .after_rule()
        .with_submenu()
        .with_mnemonic('T'),
    ContextItem::without_chord("context.close-tab", ContextAction::TabClose).with_mnemonic('C'),
    ContextItem::without_chord("context.close-all-tabs", ContextAction::TabCloseAll)
        .with_mnemonic('l'),
];

/// The tab's menu that the window draws: the boundaries above with the **merge
/// rule** applied (`merged`).
pub const TAB_ITEMS: [ContextItem; 7] = merged(TAB_ITEMS_BOUNDARIES);

/// The **tunnel row**'s menu: a right click on a tunnel in the Tools tab.
const TUNNEL_ITEMS_BOUNDARIES: [ContextItem; 5] = [
    ContextItem::without_chord("context.tunnel-start", ContextAction::TunnelStart)
        .with_mnemonic('S'),
    ContextItem::without_chord("context.tunnel-stop", ContextAction::TunnelStop).with_mnemonic('t'),
    ContextItem::without_chord("context.tunnel-duplicate", ContextAction::TunnelDuplicate)
        .after_rule()
        .with_mnemonic('D'),
    ContextItem::without_chord("context.tunnel-edit", ContextAction::TunnelEdit)
        .after_rule()
        .with_mnemonic('E'),
    ContextItem::without_chord("context.tunnel-delete", ContextAction::TunnelDelete)
        .with_mnemonic('l'),
];

/// The tunnel row's menu that the window draws.
pub const TUNNEL_ITEMS: [ContextItem; 5] = merged(TUNNEL_ITEMS_BOUNDARIES);

/// The **macro row**'s menu: a right click on a macro of the Macros panel,
/// or `Shift+F10` / the Menu key on the focused row.
const MACRO_ITEMS_BOUNDARIES: [ContextItem; 6] = [
    ContextItem::without_chord("context.macro-play", ContextAction::MacroPlay).with_mnemonic('P'),
    ContextItem::without_chord("context.macro-edit", ContextAction::MacroEdit)
        .after_rule()
        .with_mnemonic('E'),
    ContextItem::without_chord("context.macro-rename", ContextAction::MacroRename)
        .with_mnemonic('R'),
    ContextItem::without_chord("context.macro-duplicate", ContextAction::MacroDuplicate)
        .with_mnemonic('D'),
    ContextItem::without_chord("context.macro-export", ContextAction::MacroExport)
        .with_mnemonic('x'),
    ContextItem::without_chord("context.macro-delete", ContextAction::MacroDelete)
        .after_rule()
        .with_mnemonic('l'),
];

/// The macro row's menu that the window draws.
pub const MACRO_ITEMS: [ContextItem; 6] = merged(MACRO_ITEMS_BOUNDARIES);

/// The toolbar *Split* button's menu, measured in other clients.
const SPLIT_ITEMS_BOUNDARIES: [ContextItem; 7] = [
    ContextItem::without_chord("context.single-terminal-mode", ContextAction::SplitSingle)
        .with_mnemonic('S'),
    ContextItem::without_chord("context.split-vertically", ContextAction::SplitVertical)
        .after_rule()
        .with_mnemonic('p'),
    ContextItem::without_chord("context.split-horizontally", ContextAction::SplitHorizontal)
        .with_mnemonic('l'),
    ContextItem::without_chord("context.split-into-four", ContextAction::SplitFour)
        .with_mnemonic('i'),
    // What the new pane of an ssh pane is — a marked choice of two.
    ContextItem::without_chord(
        "context.split-with-same-host",
        ContextAction::SplitUseSameHost,
    )
    .after_rule()
    .marked()
    .with_mnemonic('N'),
    ContextItem::without_chord("context.split-with-local", ContextAction::SplitUseLocal)
        .marked()
        .with_mnemonic('e'),
    // A one-shot choice, not a mode — it opens the picker and splits.
    ContextItem::without_chord("context.split-with-bookmark", ContextAction::SplitBookmark)
        .with_mnemonic('w'),
];

/// The *Split* menu that the window draws: the boundaries above with the
/// **merge rule** applied (`merged`).
pub const SPLIT_ITEMS: [ContextItem; 7] = merged(SPLIT_ITEMS_BOUNDARIES);

/// Which table the open context menu shows.
///
/// It is a **field of the menu's state** and not a global, because the panel
/// and the hit map have to agree about which rows are on the screen — and the
/// only one who knows is the one who opened the menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Rows {
    /// The design's table: the text in the pane.
    #[default]
    Terminal,
    /// The host menu: the host in the sidebar — a host with a private key.
    Host,
    /// The host menu of a host with **no** private key: *Install key…*.
    HostNoKey,
    /// The folder menu, when a host of the folder has a key.
    FolderRotate,
    /// The folder menu, when no host of the folder has a key.
    FolderInstall,
    /// The **empty space** of the sidebar: the three ways in — a new session, a
    /// new folder and the hosts of the ssh config.
    TreeEmpty,
    /// The **SFTP browser**'s menu on a row.
    SftpRow,
    /// The **SFTP browser**'s menu on a single **file** row: *Duplicate…* too.
    SftpFileRow,
    /// The **SFTP browser**'s menu on its empty space.
    SftpEmpty,
    /// The **Files page**'s menu on a row.
    ///
    /// The page's own two actions — the **rename** and the **removal** — and
    /// not the browser's: a right click on a row of the page opened the
    /// **terminal's** menu, whose default is *paste*, and a paste behind a
    /// file list is a paste nobody asked for.
    FilesRow,
    /// The **Files page**'s *More* menu — the **local** pane's commands.
    FilesMoreLocal,
    /// The **Files page**'s *More* menu — the **remote** pane's commands.
    FilesMoreRemote,
    /// A **session tab**'s menu: broadcast selection, moving, reopening, and *Close tab*.
    Tab,
    /// A **tunnel row**'s menu: Start, Stop, Duplicate.
    Tunnel,
    /// A **macro row**'s menu: Play, Edit, Rename, Duplicate, Export,
    /// Delete.
    Macro,
    /// The toolbar *Split* button's menu: the four modes.
    Split,
}

impl Rows {
    /// The rows of this table, with the **merge rule** applied: the rows the
    /// window draws.
    ///
    /// The `*_BOUNDARIES` table keeps the boundaries as authored; these are the
    /// built rows, which is what the painter and the hit map
    /// (`chrome::context_menu_rows`, which is both) read — so neither can see a
    /// separator the other does not.
    pub fn items(self) -> &'static [ContextItem] {
        match self {
            Rows::Terminal => &ITEMS,
            Rows::Host => &HOST_ITEMS,
            Rows::HostNoKey => &HOST_ITEMS_NO_KEY,
            Rows::FolderRotate => &FOLDER_ITEMS_ROTATE,
            Rows::FolderInstall => &FOLDER_ITEMS_INSTALL,
            Rows::TreeEmpty => &TREE_EMPTY_ITEMS,
            Rows::SftpRow => &SFTP_ROW_ITEMS,
            Rows::SftpFileRow => &SFTP_FILE_ROW_ITEMS,
            Rows::SftpEmpty => &SFTP_EMPTY_ITEMS,
            Rows::FilesRow => &FILES_ROW_ITEMS,
            Rows::FilesMoreLocal => &FILES_MORE_LOCAL_ITEMS,
            Rows::FilesMoreRemote => &FILES_MORE_REMOTE_ITEMS,
            Rows::Tab => &TAB_ITEMS,
            Rows::Tunnel => &TUNNEL_ITEMS,
            Rows::Macro => &MACRO_ITEMS,
            Rows::Split => &SPLIT_ITEMS,
        }
    }
}

/// One row of the **Syntax highlighting** submenu.
///
/// The **name** and the **label** are two things: the name is what the setting and the
/// bookmark hold, and the label is what a person reads.
///
/// The **label is owned**, because a **user** definition's label is the `Name=`
/// its own file carries — a sentence the person wrote, which no `&'static str`
/// could hold.
#[derive(Debug, Clone, PartialEq)]
pub struct SyntaxItem {
    /// The name the setting takes — `none`, `standard`, `custom-3`.
    pub name: &'static str,
    /// The label a person reads.
    pub label: String,
    /// The row's optional semantic swatch (tab colours only).
    pub swatch: Option<[f32; 4]>,
    /// The submenu's keyboard mnemonic and its byte offset in `label`.
    pub mnemonic: Option<char>,
    pub mnemonic_byte: Option<usize>,
}

/// The submenu's rows are [`MenuRow`]s too, so the one shared painter and the
/// one `menu_layout` draw it: the dot column is its marker column and it is
/// **always** reserved, because the name in force is always marked with the dot.
impl MenuRow for SyntaxItem {
    fn label(&self) -> &str {
        &self.label
    }

    fn hint(&self) -> Option<&str> {
        // A submenu row is a name and nothing else: no chord, and no phase —
        // every name it lists is one the schema accepts.
        None
    }

    fn has_marker(&self) -> bool {
        true
    }

    fn swatch(&self) -> Option<[f32; 4]> {
        self.swatch
    }

    fn mnemonic(&self) -> Option<char> {
        self.mnemonic
    }

    fn mnemonic_byte(&self) -> Option<usize> {
        self.mnemonic_byte
    }
}

/// The **catalogue key** of a built-in preset's label, by the preset's **name**
/// (the setting value).
///
/// The names and the English sentences are the termcore's one table
/// (`presets::PRESETS`), which `emt syntax ls` prints too; the **menu's**
/// label is the catalogue's, so a Serbian window reads *Standardne ključne reči*
/// where the listing (a command's output, not the window) keeps the English.
/// The two texts are pinned equal by `tests/menu_catalogue.rs`, so a preset
/// renamed in one place fails the build. Every key is a literal `tr!` here, so
/// the orphan check and the pseudo-locale gate see it like any other.
fn preset_label(name: &str) -> String {
    let value = match name {
        "standard" => emuterra_session::tr!("syntax-preset.standard"),
        "unix-shell" => emuterra_session::tr!("syntax-preset.unix-shell"),
        "cisco" => emuterra_session::tr!("syntax-preset.cisco"),
        "perl" => emuterra_session::tr!("syntax-preset.perl"),
        "sql" => emuterra_session::tr!("syntax-preset.sql"),
        other => panic!("the preset `{other}` has no catalogue key in `preset_label`"),
    };
    // A submenu row has no mnemonic of its own; the marker is still stripped — a
    // marker drawn as text is a character nobody wrote.
    emuterra_session::i18n::split_marker(&value).text
}

/// The six **built-in** names of the **Syntax highlighting** submenu, in the usual
/// order.
///
/// **One list.** The submenu draws it, the Settings page's `terminal.syntax` row
/// validates against the schema's copy of it, and `emt show` prints it — three
/// places that listed the names separately would be three places that could
/// disagree about what a person may pick.
///
/// The eight **user** definitions (`custom-1`…`custom-8`) are **not** here:
/// they are files on the person's disk, and a row for a file that is not there
/// is a row that does nothing. They are added by
/// [`crate::syntax::menu_items`], which reads the directory.
pub fn built_in_items() -> Vec<SyntaxItem> {
    // The **names** come from the termcore's one table (`presets::PRESETS`); the
    // **labels** come from the catalogue.
    let mut items = vec![SyntaxItem {
        name: emuterra_termcore::syntax::presets::NONE_NAME,
        label: emuterra_session::i18n::split_marker(&emuterra_session::tr!("syntax-preset.none"))
            .text,
        swatch: None,
        mnemonic: None,
        mnemonic_byte: None,
    }];
    for (name, _label) in emuterra_termcore::syntax::presets::PRESETS {
        items.push(SyntaxItem {
            name,
            label: preset_label(name),
            swatch: None,
            mnemonic: None,
            mnemonic_byte: None,
        });
    }
    items
}

/// The tab menu's nine colour choices, using the exact palette of the tab mark.
pub fn tab_colour_items() -> Vec<SyntaxItem> {
    const COLOURS: &[(&str, &str)] = &[
        ("none", "context.tab-colour-none"),
        ("red", "context.tab-colour-red"),
        ("orange", "context.tab-colour-orange"),
        ("yellow", "context.tab-colour-yellow"),
        ("green", "context.tab-colour-green"),
        ("teal", "context.tab-colour-teal"),
        ("blue", "context.tab-colour-blue"),
        ("indigo", "context.tab-colour-indigo"),
        ("gray", "context.tab-colour-gray"),
    ];
    COLOURS
        .iter()
        .map(|(name, key)| {
            let marked = emuterra_session::i18n::split_marker(&emuterra_session::tr!(key));
            SyntaxItem {
                name,
                label: marked.text,
                swatch: crate::chrome::tab_color_swatch(name, [0.0; 4]),
                mnemonic: marked.letter,
                mnemonic_byte: marked.letter_byte,
            }
        })
        .collect()
}

/// The width of the submenu's **dot column** — the marker beside the name that
/// is in force.
///
/// A **drawn** dot and not a glyph: the submenu's labels are drawn in the
/// chrome face, and a check mark is not in every face a person may choose, so
/// a tick would be a `.notdef` box in half the world's fonts. Six pixels of
/// `accent` is the same answer with no font risk.
///
/// ## Why 6 px is not on the 4 px grid
///
/// Six pixels is 1.5 spacing units, and the value **stays** there: the grid
/// governs the **air** between things — the key gap, the panel's padding — and
/// this is the **size of the mark** itself, not a distance. It is deliberate.
pub const DOT_PX: f32 = 6.0;

/// The state of an open **submenu**: the rows it shows, which row the keyboard
/// is on, and which name is in force.
///
/// The **active** one is a separate field from the **selected** one, because
/// they are different facts: the selected row is where the keyboard is, and the
/// active one is what the pane is using. A person who opens the submenu and
/// moves the keyboard has not changed anything yet.
///
/// The **rows are held here** and not read out of a table, because the list is
/// no longer a constant: the eight **user** definitions are files on the
/// person's disk, and the submenu shows the ones that are there. A table the
/// painter and the hit map both read would be two answers to "what does this
/// submenu show", and the two would disagree the moment a file appeared.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Submenu {
    /// The rows the submenu shows.
    pub items: Vec<SyntaxItem>,
    /// The row `Up`/`Down` is on. `None` until a key moves it.
    pub selected: Option<usize>,
    /// The index of the name that is in force, drawn with a dot.
    pub active: usize,
}

impl Submenu {
    /// A submenu over the given rows, with `active` in force.
    ///
    /// ## The keyboard starts **on** the name that is in force
    ///
    /// Not on nothing, and that is a decision: this list's first row is
    /// *None*, so a submenu that opened with nothing highlighted would send the
    /// first `Down` to *None* — and a person who pressed `Down` and `Enter` to
    /// look at the choices would have **turned the highlighting off**. The
    /// keyboard starts on the current value, `Down` moves away from it and
    /// `Enter` confirms it.
    pub fn new(items: Vec<SyntaxItem>, active: usize) -> Submenu {
        Submenu {
            items,
            selected: Some(active),
            active,
        }
    }

    /// A submenu whose active name is **not one of the rows** — a user's own
    /// definition that is not there, or a name this build does not have.
    ///
    /// The keyboard starts on **nothing**: there is no row to start on, and
    /// pointing at row zero would claim the current choice is *None*.
    pub fn unknown(items: Vec<SyntaxItem>) -> Submenu {
        Submenu {
            items,
            selected: None,
            active: usize::MAX,
        }
    }

    /// The next row `Down` goes to, or the same one at the end.
    ///
    /// **Wraps round**, for the reason [`crate::chrome::ContextMenuState::move_down`]
    /// gives: a menu that stops at the last row is a menu where `Down` does
    /// nothing at the bottom.
    pub fn move_down(&mut self, n: usize) -> Option<usize> {
        self.selected = Some(match self.selected {
            None => 0,
            Some(i) if i + 1 >= n => 0,
            Some(i) => i + 1,
        });
        self.selected.filter(|_| n > 0)
    }

    /// The row `Up` goes to.
    pub fn move_up(&mut self, n: usize) -> Option<usize> {
        self.selected = Some(match self.selected {
            None => n.saturating_sub(1),
            Some(0) => n.saturating_sub(1),
            Some(i) => i - 1,
        });
        self.selected.filter(|_| n > 0)
    }
}

/// The menu's own settings, all from the schema.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MenuMetrics {
    /// One row's height — the **vocabulary's** menu row
    /// ([`crate::widgets::menu_row_height`]), not a number of the menu's own (see
    /// [`Self::for_chrome`]).
    pub row_h: f32,
    /// Padding inside the panel on every side.
    pub pad: f32,
    /// The gap between the label and the key hint.
    pub key_gap: f32,
    /// The height of a **group separator** — a rule between two groups.
    pub rule_h: f32,
}

impl MenuMetrics {
    /// The metrics, from the **measured** line and the density the chrome is
    /// already using.
    ///
    /// ## The row is the vocabulary's **menu** row
    ///
    /// [`crate::widgets::menu_row_height`] is the whole of it — `ceil(line)` plus
    /// the density's padding on **one** side, rounded up to `ui.spacing_unit` —
    /// and this function asks it rather than repeating the arithmetic. That is
    /// the drop-down's row (24 / 20 / 20 px at the shipped defaults) and **not**
    /// the content row the panels draw ([`crate::widgets::row_height`], 32 / 24 /
    /// 24): a drop-down's row is one line in a packed list, and this panel's own
    /// `pad` is the other side, so the panel is not padded twice.
    ///
    /// ## Why the two are two numbers and one home
    ///
    /// An earlier round made this the content row to delete a second spelling of
    /// the arithmetic, and the measurement killed it: at 32 px the terminal
    /// menu's twenty-one rows hide **four** of themselves in an 800x600 window —
    /// the size `ci/button-sweep.sh` uses, whose clicks on those rows are the
    /// proof that the mouse reaches every row — so a classic menu is a packed
    /// list, not a panel. The defect was never that the menu and the panels had
    /// different numbers; it was that the menu's number had no home in the
    /// vocabulary. Both numbers have one now.
    ///
    /// ## The panel and the columns
    ///
    /// The panel's padding is **three spacing units** — twelve pixels —, the gap
    /// between the label and the hint column is **six** spacing units —
    /// twenty-four pixels —, and a separator is one. Those three are the menu's
    /// own and stay here.
    pub fn for_chrome(cfg: &crate::chrome::ChromeConfig, m: &Measurer) -> MenuMetrics {
        MenuMetrics {
            row_h: crate::widgets::menu_row_height(m, cfg),
            pad: cfg.units(3.0),
            key_gap: cfg.units(6.0),
            rule_h: crate::look::FormTokens::from(cfg).hairline,
        }
    }

    /// How tall the whole menu is with `n` items and no separators.
    pub fn height_for(self, n: usize) -> f32 {
        self.pad * 2.0 + self.row_h * n as f32
    }
}

/// Where the menu is and which rows are visible.
#[derive(Debug, Clone, PartialEq)]
pub struct MenuLayout {
    /// The panel, already moved so it fits inside `window`.
    pub panel: Band,
    /// One row per **visible** item, in order.
    pub rows: Vec<Band>,
    /// The **group separators** that are drawn, in order.
    ///
    /// They are bands of their own — the painter draws them where the layout put
    /// them, and the hit map is built from the same call, so a rule cannot be
    /// drawn in one place and clicked in another (it is not a target: a click on
    /// a rule lands on the panel and closes the menu, like a click on a gap).
    pub rules: Vec<Band>,
    /// Which of [`ITEMS`] the first visible row is, so `rows[0]` can be traced back.
    ///
    /// Not always zero: a window too short for the whole table shows a window of
    /// rows around the keyboard's row, so the last row is reachable and not only
    /// counted.
    pub first_item: usize,
    /// How many rows are not shown — above **and** below the window of rows.
    ///
    /// It is a **count for the window**, not a sentence on the screen: nothing
    /// paints an overflow marker, so what a person sees is a menu that ends at
    /// the window's edge. The rows it counts are reached with the keyboard — see
    /// [`menu_layout`]'s note on the row window following the selection.
    pub hidden: usize,
    /// The metrics the layout was built with, so the painter needs no second
    /// answer to "how tall is a row".
    pub metrics: MenuMetrics,
}

/// The panel's origin, moved so the whole menu is inside `window`.
///
/// A menu that opens at the pointer near the bottom-right corner is invisible, and the person
/// has to move the pointer somewhere else to find it — which defeats the gesture that opened
/// it.
///
/// The order is the near edge first: if the menu does not fit below, it goes **above**; if
/// it does not fit above either, it is capped to the window and [`MenuLayout::hidden`] counts
/// what could not be shown.
pub fn menu_origin(at: (f32, f32), size: (f32, f32), window: Band) -> (f32, f32) {
    let mut x = at.0;
    let mut y = at.1;
    if x + size.0 > window.x + window.w {
        // Flush to the **right** edge, so the menu opens *leftwards* from the pointer by as
        // little as it can rather than by its full width.
        x = (window.x + window.w - size.0).max(window.x);
    }
    if y + size.1 > window.y + window.h {
        y = (at.1 - size.1).max(window.y);
    }
    (x, y)
}

/// What a menu row needs to be **measured** and **drawn**.
///
/// ## Why this exists
///
/// The context menu's rows and the menu bar's rows are **different things** — one
/// carries a [`ContextAction`], the other a [`crate::chrome::ChromeAction`] — and
/// the panel that draws them is the same panel. The trait is what lets **one**
/// geometry function serve both, so the menu bar's drop-down cannot become a
/// second copy of the arithmetic that already has to agree with the painter: a
/// panel drawn at one place and clicked at another is a click that does nothing.
pub trait MenuRow {
    /// The row's label.
    fn label(&self) -> &str;
    /// The text in the row's right-hand column, if the row has any.
    ///
    /// A chord for the context menu; a chord **or** the reason the row is not built
    /// for the menu bar — and both are in the same column, so a panel with a
    /// disabled row reads the same way as a panel with a shortcut.
    fn hint(&self) -> Option<&str>;
    /// The letter this row answers to **while its menu is open**, or `None` when
    /// it has none.
    ///
    /// A **table** fact: the menu bar's table states it on
    /// [`crate::menu_bar::MenuBarEntry::mnemonic`], the context menu's on
    /// [`ContextItem::mnemonic`], and the syntax submenu's rows answer `None`
    /// because a user's own definition is a file whose first letter no table
    /// can know.
    fn mnemonic(&self) -> Option<char> {
        None
    }
    /// **Where** [`Self::mnemonic`] stands in [`Self::label`], as a byte offset.
    ///
    /// The painter underlines **this** glyph and not the first occurrence of the
    /// same character: a translated label may carry the letter in an earlier
    /// word than the marker does (`Zatvori &tab` marks the `t` of *tab*, and
    /// `Sa&ve &as` marks the `v`). The value is the catalogue marker's position
    /// ([`emuterra_session::i18n::Marked::letter_byte`]), or the letter's first
    /// occurrence when the table's letter is the fallback.
    ///
    /// `None` means the row carries no position, and the painter draws no
    /// underline rather than guessing one.
    fn mnemonic_byte(&self) -> Option<usize> {
        None
    }
    /// Whether the row carries a **marker column** — a tick beside a toggle.
    ///
    /// The **capacity** and not the state: the panel reserves the column whether or
    /// not the toggle is on, or a menu whose first tick appeared would push every
    /// label to the right.
    fn has_marker(&self) -> bool {
        false
    }
    /// A small semantic colour displayed before the row's label.
    fn swatch(&self) -> Option<[f32; 4]> {
        None
    }
    /// Whether the marker is **lit** — a toggle that is on.
    ///
    /// A window fact and not a table fact, so the table's rows answer `false`
    /// and the painter's row view answers from the window's own state.
    fn checked(&self) -> bool {
        false
    }
    /// Whether the row cannot be chosen.
    ///
    /// A row that is not built, or one that needs a selection
    /// the window does not have. It is still **drawn** and still **hit**: the
    /// person can read *why* it does nothing, and clicking it reports that.
    fn disabled(&self) -> bool {
        false
    }
    /// Whether the keyboard is on this row. A window fact, like [`Self::checked`].
    fn selected(&self) -> bool {
        false
    }
    /// Whether a **group separator** is drawn above this row.
    ///
    /// Row-model data: the table says where the groups are and the layout turns
    /// that into a band, so the painter has no list of "rows that happen to be
    /// after a rule" of its own.
    fn separator_before(&self) -> bool {
        false
    }
    /// Whether the row **opens a submenu**, drawn with a chevron in the hint
    /// column.
    fn opens_submenu(&self) -> bool {
        false
    }
    /// The target this row answers to, for the hover and press lookup.
    ///
    /// [`crate::chrome::Hit::Nothing`] for a table row: a target belongs to the
    /// **window's** row view, which is what the painter and the hit map take.
    fn hit(&self) -> crate::chrome::Hit {
        crate::chrome::Hit::Nothing
    }
}

/// Whether the row at `index` draws a rule: the **merge rule** in one place.
///
/// ## The rule
///
/// **A rule is kept unless exactly one row stands above it and below the rule
/// before it; a rule with no rule above it is always kept.** The "group above" a
/// rule is the rows between it and the previous authored boundary, so a single
/// row there means the two groups join.
///
/// Two consequences are worth naming:
///
/// * The **first** group is never merged into the second, so the first rule is
///   always kept. The top of a menu is where a person starts reading, and the
///   rule under the first row is what says the primary action ends here.
/// * A **trailing** group of one keeps its rule **only when the group above it
///   holds two or more rows**. `A B | C | D` draws **one** rule, after `B`:
///   `D`'s rule follows the single row `C`, so it is dropped and `C` and `D` sit
///   together. The rule is not what says the list ends here.
///
/// A rule above the **first** row is not a boundary at all — the panel's top edge
/// is not a group — so this answers `false` for index 0 whatever its flag says.
/// The painter and the layout already ignored that flag; counting it was a second
/// answer to the same question.
///
/// ## Why this is a function over flags
///
/// The same rule builds the context menu's tables (`merged`, at compile time)
/// and the menu bar's drop-down rows (`crate::menu_bar::OpenMenu::open`, at run
/// time), and it counts them ([`separators_in`]). One implementation, so the rows
/// the painter draws and the rows the hit map reads cannot disagree about where a
/// rule is — and a count cannot disagree with the drawing.
pub const fn rule_is_kept(flags: &[bool], index: usize) -> bool {
    if index == 0 || index >= flags.len() || !flags[index] {
        return false;
    }
    // The rule's own index and the row the rule before it stands on: the group
    // above this one is the rows between the two.
    let mut rule = 0;
    let mut previous = 0;
    let mut i = 0;
    while i < index {
        if i > 0 && flags[i] {
            rule += 1;
            previous = i;
        }
        i += 1;
    }
    !(rule > 0 && index - previous == 1)
}

/// How many of `flags` are rules once the merge rule has been applied.
pub(crate) fn count_rules(flags: &[bool]) -> usize {
    (0..flags.len())
        .filter(|index| rule_is_kept(flags, *index))
        .count()
}

/// A table's rows with the **merge rule** applied: the rows the window draws.
///
/// `const` so a table is built from its authored boundaries at compile time
/// (`pub const ITEMS = merged(ITEMS_BOUNDARIES)`): the painter and the hit map
/// read [`Rows::items`], which never allocates, so the merge cannot be a step
/// somebody forgets at run time.
const fn merged<const N: usize>(rows: [ContextItem; N]) -> [ContextItem; N] {
    let mut flags = [false; N];
    let mut i = 0;
    while i < N {
        flags[i] = rows[i].separator_before;
        i += 1;
    }
    let mut out = rows;
    let mut i = 0;
    while i < N {
        out[i].separator_before = rule_is_kept(&flags, i);
        i += 1;
    }
    out
}

/// How many rules the rows draw, counted **after** the merge rule.
///
/// The count is a fact of the **table** and not of the painter: the painter and
/// the hit map read the same rows, so the only honest place to ask what a menu
/// draws is here.
pub fn separators_in<R: MenuRow>(rows: &[R]) -> usize {
    let flags: Vec<bool> = rows.iter().map(|row| row.separator_before()).collect();
    count_rules(&flags)
}

/// The row a **bare** letter reaches while the menu is open, or `None` when no
/// row answers to it.
///
/// ## One look-up for both surfaces
///
/// The menu bar's drop-down and the context menu are the same panel
/// ([`crate::chrome::paint_menu_surface`]) and their rows answer the same
/// question, so the search is here and not twice in the two callers. The rows
/// passed in are the **built** ones — [`crate::menu_bar::OpenMenu::rows`] and
/// the window's own [`crate::chrome::ContextMenuState`] view of its table — so
/// [`MenuRow::disabled`] is the same fact the painter draws, and a row the
/// window cannot press answers to no letter.
///
/// The comparison is **case-insensitive** as
/// [`emuterra_session::i18n::mnemonic_matches`] defines it — the same folding
/// [`crate::menu_bar::menu_for_mnemonic`] uses, and the Unicode one, because a
/// marked letter may be `č`, `ž` or `đ`. The reason it is folded at all: the
/// character winit reports follows the layout and `Shift`, and `Alt+Shift+N` is
/// the same gesture as `Alt+n`.
pub fn row_for_mnemonic<R: MenuRow>(rows: &[R], letter: char) -> Option<usize> {
    rows.iter().position(|row| {
        !row.disabled()
            && row
                .mnemonic()
                .is_some_and(|m| emuterra_session::i18n::mnemonic_matches(m, letter))
    })
}

impl MenuRow for ContextItem {
    /// The row's **catalogue key** — and not the sentence a person reads.
    ///
    /// The painted row is [`crate::chrome`](crate)'s `PaintedRow`, which reads the
    /// catalogue with this key; a table row handed to a painter **directly**
    /// would draw keys, which is why the window has one painter and it builds
    /// the painted rows first. The layout and the tests here use the key as the
    /// row's identity.
    fn label(&self) -> &str {
        self.label_key
    }

    fn hint(&self) -> Option<&str> {
        // The **chord** when the row has one, and the **phase** when it has
        // neither: the column has one thing in it, and a row that is not
        // built has nothing else to say there.
        //
        // A row whose column carries **words** ([`ContextItem::hint_key`]) has
        // no chord and no phase, so this says `None`: the words are read out
        // of the catalogue by the painter, which is the only place that can.
        self.key.or(self.phase)
    }

    fn has_marker(&self) -> bool {
        self.marker
    }

    fn disabled(&self) -> bool {
        !self.is_built()
    }

    fn separator_before(&self) -> bool {
        self.separator_before
    }

    fn opens_submenu(&self) -> bool {
        self.opens_submenu
    }

    fn mnemonic(&self) -> Option<char> {
        self.mnemonic
    }
}

/// The row of the design's table that does this thing, if there is one.
///
/// The window's **status strip** asks for it when a row is chosen and the
/// row is not built: the row carries the reason, and the note
/// is what a person learns from pressing a row that cannot work yet.
pub fn item_of(action: ContextAction) -> Option<&'static ContextItem> {
    ITEMS.iter().find(|i| i.action == action)
}

/// How wide the panel has to be for `rows`, in this font.
///
/// ## The **one** rule for the menu bar and the context menu
///
/// The width is the **label column + the gap + the shortcut column + the
/// padding** — twenty-four pixels of gap and twelve of padding — so the
/// shortcut column ends **twelve pixels inside the frame** and a word is never
/// drawn under the frame's edge.
///
/// The **marker column** is added when any row has one, for the reason
/// [`MenuRow::has_marker`] gives.
pub fn menu_width<R: MenuRow>(rows: &[R], m: MenuMetrics, measurer: &Measurer) -> f32 {
    let widest_label = rows
        .iter()
        .map(|i| measurer.width(i.label()))
        .fold(0.0f32, f32::max);
    let widest_key = rows
        .iter()
        .filter_map(|i| i.hint())
        .map(|k| measurer.width(k))
        .fold(0.0f32, f32::max);
    let marker = if rows.iter().any(|i| i.has_marker()) {
        DOT_PX + m.key_gap
    } else {
        0.0
    };
    let swatch = if rows.iter().any(|row| row.swatch().is_some()) {
        12.0 + m.key_gap
    } else {
        0.0
    };
    m.pad * 2.0 + marker + swatch + widest_label + m.key_gap + widest_key
}

/// The height of a window of `count` rows of `rows`, beginning at `first`.
///
/// The panel's padding at both ends, one row height each, and one separator for
/// every visible row that carries one. The rule above the window's **first** row
/// is not counted: at the panel's top edge it would read as a second border, and
/// a scrolled window that starts mid-group must not gain a line each frame.
fn window_height<R: MenuRow>(rows: &[R], m: MenuMetrics, first: usize, count: usize) -> f32 {
    let mut h = m.pad * 2.0 + m.row_h * count as f32;
    for row in rows.iter().skip(first + 1).take(count.saturating_sub(1)) {
        if row.separator_before() {
            h += m.rule_h;
        }
    }
    h
}

/// How many rows starting at `first` fit inside `window` — at least one.
///
/// One, not zero: a window shorter than a single row still shows its first row,
/// because a panel with nothing in it cannot be read and cannot be clicked. That
/// is the existing rule and it is why the cap counts rows instead of shrinking
/// them.
fn capacity<R: MenuRow>(rows: &[R], m: MenuMetrics, first: usize, window: Band) -> usize {
    let left = rows.len().saturating_sub(first);
    if left == 0 {
        return 0;
    }
    let mut fit = 0;
    for k in 1..=left {
        if window_height(rows, m, first, k) > window.h {
            break;
        }
        fit = k;
    }
    fit.max(1).min(left)
}

/// The rows, flipped or capped so every one of them is reachable.
///
/// `at` is where the menu was opened; `window` is where it may live; `selected`
/// is the row the keyboard is on, if any.
///
/// ## Why a window too small for the table is capped and counts the rest
///
/// The alternative — scaling the rows down until they fit — produces rows too short to hit,
/// which is worse than a missing item: a row of 4 px is a row a person cannot click and
/// cannot read. So the panel is capped and [`MenuLayout::hidden`] counts the rows that are
/// not on the screen.
///
/// **Nothing paints that count.** What a person sees is a menu that ends at the window's
/// edge, with no "more rows" marker and no scrollbar; the rows it counts are reached with
/// the keyboard, because the row window follows the selection (the section below). The
/// count is what the window's own tests and callers ask — it is not a sentence on the
/// screen, and a menu that showed it would be a different design.
///
/// ## Why the window of rows **follows the keyboard**
///
/// The taller measured rows make the cap more likely, and a cap that always kept
/// the **top** of the table would leave the last rows unreachable by the mouse
/// even though the keyboard could still select them. So the visible window
/// starts at the row the keyboard is on when that row would otherwise be below
/// it: the last row is drawn, and a click on it works. Without a selection the
/// window starts at the top, exactly as before.
pub fn menu_layout<R: MenuRow>(
    at: (f32, f32),
    rows: &[R],
    m: MenuMetrics,
    measurer: &Measurer,
    window: Band,
    selected: Option<usize>,
) -> MenuLayout {
    let n_items = rows.len();
    let width = menu_width(rows, m, measurer).min(window.w);
    let mut visible = capacity(rows, m, 0, window);
    let mut first = 0;
    if visible < n_items && n_items > 0 {
        let on = selected.unwrap_or(0).min(n_items - 1);
        first = on.saturating_sub(visible.saturating_sub(1));
        visible = capacity(rows, m, first, window);
        // A separator inside the window costs a row now and then, so the walk is
        // repeated until the selected row is inside it.
        while first + visible <= on && first + visible < n_items {
            first += 1;
            visible = capacity(rows, m, first, window);
        }
        visible = visible.min(n_items - first);
    }
    let (x, y) = menu_origin(at, (width, window_height(rows, m, first, visible)), window);
    let mut bands = Vec::with_capacity(visible);
    let mut rules = Vec::new();
    let mut cursor = y + m.pad;
    for (i, row) in rows.iter().enumerate().skip(first).take(visible) {
        if i > first && row.separator_before() && m.rule_h > 0.0 {
            rules.push(Band {
                x: x + m.pad,
                y: cursor,
                w: (width - m.pad * 2.0).max(0.0),
                h: m.rule_h,
            });
            cursor += m.rule_h;
        }
        bands.push(Band {
            x,
            y: cursor,
            w: width,
            h: m.row_h,
        });
        cursor += m.row_h;
    }
    MenuLayout {
        panel: Band {
            x,
            y,
            w: width,
            h: window_height(rows, m, first, visible),
        },
        rows: bands,
        rules,
        first_item: first,
        hidden: n_items - visible,
        metrics: m,
    }
}

/// Where the **submenu** goes: beside the main menu, to the right when it fits
/// and to the left when it does not.
///
/// ## Why it is beside and not over
///
/// A submenu that replaced the main menu would lose the thing the person was
/// reading — the main menu is what says *where* they are, and a panel that
/// takes the other's place is a panel that answers a different question. Every
/// terminal puts the submenu beside the row that opened it, and so does this.
///
/// The **top** is aligned with the main panel's, and not with the row that
/// opened it: a submenu that jumps up and down as the keyboard moves is a
/// panel a person has to chase.
pub fn submenu_origin(main: &Band, size: (f32, f32), window: Band) -> (f32, f32) {
    let mut x = main.x + main.w;
    if x + size.0 > window.x + window.w {
        // No room on the right: open it on the **left** of the main menu, and
        // not inside it — a submenu over the panel that opened it is not beside
        // it.
        x = (main.x - size.0).max(window.x);
    }
    // The vertical position is the main panel's, clamped into the window so a
    // menu near the bottom does not push its submenu off the screen.
    let y = main
        .y
        .max(window.y)
        .min((window.y + window.h - size.1).max(window.y));
    (x, y)
}

/// How wide the submenu's panel has to be.
///
/// The **widest label** plus the dot column and the gap beside it, because the
/// labels are aligned with each other and the dot is a column of its own. A
/// submenu with semantic swatches reserves the same shared swatch column and gap
/// the menu painter draws before its labels.
///
/// The labels are the ones the submenu **shows**, so a user's own definition
/// with a long name widens the panel — which is the point of measuring.
pub fn submenu_width<R: MenuRow>(m: MenuMetrics, measurer: &Measurer, items: &[R]) -> f32 {
    let widest = items
        .iter()
        .map(|i| measurer.width(i.label()))
        .fold(0.0f32, f32::max);
    let swatch = if items.iter().any(|item| item.swatch().is_some()) {
        12.0 + m.key_gap
    } else {
        0.0
    };
    m.pad * 2.0 + DOT_PX + m.key_gap + swatch + widest
}

/// The submenu's rows, beside the main menu's.
///
/// The same shape as [`menu_layout`] and for the same reason: the painter and
/// the hit map must agree about where a row is, or a click lands on the wrong
/// name. A submenu has no separators — it is one list of names — but it uses the
/// same metrics, the same cap and the same following of the keyboard's row.
pub fn submenu_layout<R: MenuRow>(
    main: &MenuLayout,
    m: MenuMetrics,
    measurer: &Measurer,
    window: Band,
    items: &[R],
    selected: Option<usize>,
) -> MenuLayout {
    let n = items.len();
    // The width is **clamped to the window**. A user's own definition can have
    // a long name, and a panel wider than the window is a panel whose right
    // edge is off the screen — and `submenu_origin` cannot help, because it
    // moves the panel and cannot shrink it. The label is ellipsized to what
    // is left by the painter, which is the same rule every other field in the
    // window follows.
    let width = submenu_width(m, measurer, items).min(window.w);
    let mut visible = capacity(items, m, 0, window);
    let mut first = 0;
    if visible < n && n > 0 {
        let on = selected.unwrap_or(0).min(n - 1);
        first = on.saturating_sub(visible.saturating_sub(1));
        visible = capacity(items, m, first, window).min(n - first);
    }
    let h = window_height(items, m, first, visible);
    let (x, y) = submenu_origin(&main.panel, (width, h), window);
    let rows = (0..visible)
        .map(|i| Band {
            x,
            y: y + m.pad + m.row_h * i as f32,
            w: width,
            h: m.row_h,
        })
        .collect();
    MenuLayout {
        panel: Band { x, y, w: width, h },
        rows,
        rules: Vec::new(),
        first_item: first,
        hidden: n - visible,
        metrics: m,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use emuterra_session::i18n::Catalogue;
    #[cfg(test)]
    use emuterra_session::Settings;

    /// The English catalogue, parsed once.
    static ENGLISH: std::sync::LazyLock<Catalogue> = std::sync::LazyLock::new(|| {
        emuterra_session::i18n::builtin("en").expect("the English catalogue")
    });

    /// The Serbian catalogue, parsed once.
    static SERBIAN: std::sync::LazyLock<Catalogue> = std::sync::LazyLock::new(|| {
        emuterra_session::i18n::builtin("sr-Latn").expect("the Serbian catalogue")
    });

    /// The English text of a row's key.
    ///
    /// The tables hold the **key** and the catalogue holds the sentence; a test
    /// that quoted the sentence again would be a test that could agree with a
    /// wrong row.
    fn english(key: &str) -> &'static str {
        ENGLISH
            .get(key)
            .unwrap_or_else(|| panic!("`{key}` is not in the English catalogue"))
    }

    #[test]
    fn session_tab_menu_exposes_reopen_closed_tab() {
        let item = TAB_ITEMS
            .iter()
            .find(|item| item.action == ContextAction::TabReopenClosed)
            .expect("the session tab menu has a reopen action");
        assert_eq!(english(item.label_key), "Reopen closed tab");
        assert_eq!(
            Rows::Tab
                .items()
                .iter()
                .filter(|row| row.action == ContextAction::TabReopenClosed)
                .count(),
            1
        );
    }

    #[test]
    fn every_menu_item_is_here_and_in_its_order() {
        // A test that lists the labels again is a test that can be edited to agree with a
        // wrong menu, so the **order** is asserted and the labels are read from the
        // catalogue, which is the one home of the text.
        let labels: Vec<&str> = ITEMS.iter().map(|i| english(i.label_key)).collect();
        assert_eq!(
            labels,
            vec![
                "Copy",
                "Paste",
                "Paste and import",
                "Select all",
                "Select word",
                "Select line",
                "Select to line start",
                "Select to line end",
                "Copy as HTML",
                "Clear scrollback",
                "Find…",
                "Split here",
                "Split vertically",
                "Split horizontally",
                "Mark prompt",
                "Syntax highlighting",
                "Syntax definitions…",
                "Re-run last command",
                "Ask AI…",
                "Copy with colors",
                // The row that moves the pane into another window of the
                // process.
                "Move to window…",
            ]
        );
    }

    #[test]
    fn the_items_without_a_key_are_exactly_the_dashed_ones() {
        // `key: None` is a **different** thing from `Some("")`, and printing an empty
        // column for them would be claiming a shortcut exists. `Split Here` joined them.
        //
        // The two **gesture** rows are not among them: they print words in the
        // column (`double click`, `triple click`) and no chord, so the column is
        // not empty — it holds the catalogue's words (`hint_key`).
        let none: Vec<&str> = ITEMS
            .iter()
            .filter(|i| i.key.is_none() && i.hint_key.is_none())
            .map(|i| english(i.label_key))
            .collect();
        assert_eq!(
            none,
            vec![
                "Paste and import",
                "Copy as HTML",
                "Split here",
                "Split vertically",
                "Split horizontally",
                // The submenu's row carries **no** chord, because the
                // choices are made inside the submenu with
                // `Right`/`Up`/`Down`/`Enter` and not by a sequence.
                "Syntax highlighting",
                // The **editor**'s row carries **no** chord, for the same
                // reason — it opens a panel, and the choices are made inside
                // it.
                "Syntax definitions…",
                "Copy with colors",
                // The row opens a panel, and the choices are made inside it —
                // so it carries **no** chord.
                "Move to window…",
            ]
        );
        assert!(
            ITEMS.iter().all(|i| i.key != Some("")),
            "an item has `Some(\"\")` where it should have `None`"
        );
    }

    #[test]
    fn the_gesture_rows_print_the_catalogue_words_and_not_a_chord() {
        // *double click* and *triple click* are **English words** in a column a
        // person reads, so the catalogue holds them (`context.select-word.hint`)
        // and the table holds the key. A row that printed the words from the
        // table would put English in a Serbian window.
        let gestures: Vec<(&str, Option<&str>)> = ITEMS
            .iter()
            .filter(|i| i.hint_key.is_some())
            .map(|i| (i.label_key, i.hint_key))
            .collect();
        assert_eq!(
            gestures,
            vec![
                ("context.select-word", Some("context.select-word.hint")),
                ("context.select-line", Some("context.select-line.hint")),
            ],
            "the rows whose key column carries words are the two gestures and nothing else"
        );
        assert!(
            ITEMS
                .iter()
                .all(|i| !(i.key.is_some() && i.hint_key.is_some())),
            "a row carries both a chord and words: the column has one thing in it"
        );
    }

    #[test]
    fn the_chords_are_the_expected_ones() {
        // The value of the two moved cells, spelled out here as well as in the plan, and
        // for the reason every other transcription in this file gives: a test that only
        // said "the rows are right" would pass with the rows unchanged, which is the state
        // the two of them were wrong in.
        let chord = |key: &str| {
            ITEMS
                .iter()
                .find(|i| i.label_key == key)
                .and_then(|i| i.key)
        };
        assert_eq!(
            chord("context.mark-prompt"),
            Some("ctrl+shift+m"),
            "the Mark Prompt row's chord"
        );
        assert_eq!(
            chord("context.split-here"),
            None,
            "the Split Here row is `—`: both split chords belong to the other two"
        );
    }

    #[test]
    fn no_two_items_share_an_action() {
        // Two items with one action is a menu with two buttons for one thing, and a key test
        // that maps actions to keys then finds a key that means two different things.
        let mut seen = std::collections::HashSet::new();
        for item in ITEMS {
            assert!(
                seen.insert(item.action),
                "`{}` repeats an action that another row already has",
                item.label_key
            );
        }
    }

    #[test]
    fn every_key_that_exists_is_unique_across_the_menu() {
        // The same reason, for keys: `ctrl+shift+v` on two rows means the keyboard cannot
        // say which one a person meant.
        let mut seen = std::collections::HashSet::new();
        for item in ITEMS.iter().filter(|i| i.key.is_some()) {
            let key = item.key.expect("filtered above");
            assert!(
                seen.insert(key),
                "`{}` and another row both claim `{key}`",
                item.label_key
            );
        }
    }

    #[test]
    fn the_copy_items_are_the_ones_that_need_a_selection() {
        // What the menu greys out.
        let needs: Vec<&str> = ITEMS
            .iter()
            .filter(|i| i.action.needs_selection())
            .map(|i| english(i.label_key))
            .collect();
        assert!(needs.contains(&"Copy"));
        assert!(needs.contains(&"Copy as HTML"));
        // The **selection** rows are not among them. They *make* a selection,
        // so with nothing selected they do what their names say — and their
        // chords work with nothing selected too.
        assert!(
            !needs.contains(&"Select word"),
            "Select Word makes a selection; greying it out with nothing selected is a row \
             that cannot be used"
        );
        assert!(
            !needs.contains(&"Select to line end"),
            "Select to Line End makes a selection; greying it out is a row that cannot be \
             used"
        );
        assert!(
            !needs.contains(&"Paste"),
            "Paste is disabled when nothing is selected, which would make it useless"
        );
        assert!(
            !needs.contains(&"Clear scrollback"),
            "the scrollback can be cleared with nothing selected"
        );
    }

    #[test]
    fn a_menu_opens_at_the_pointer_when_it_fits() {
        let window = Band {
            x: 0.0,
            y: 0.0,
            w: 1200.0,
            h: 800.0,
        };
        let (x, y) = menu_origin((300.0, 200.0), (220.0, 480.0), window);
        assert_eq!((x, y), (300.0, 200.0), "a menu with room was moved");
    }

    #[test]
    fn a_menu_near_the_bottom_flips_above_the_pointer() {
        // Without this the menu opens below the pointer and is invisible — and "the menu is
        // off-screen" needs a screenshot to notice.
        let window = Band {
            x: 0.0,
            y: 0.0,
            w: 1200.0,
            h: 800.0,
        };
        let (x, y) = menu_origin((300.0, 700.0), (220.0, 480.0), window);
        assert_eq!(x, 300.0, "the menu moved sideways as well as up");
        assert_eq!(y, 220.0, "the menu did not flip above the pointer");
        assert!(
            y + 480.0 <= window.h,
            "the flipped menu still runs past the bottom: {y} + 480 > {}",
            window.h
        );
    }

    #[test]
    fn a_menu_near_the_right_edge_moves_left_by_as_little_as_it_can() {
        // Flush with the right edge, so it opens leftwards by the least amount that fits —
        // not by its full width, which would cover most of the screen.
        let window = Band {
            x: 0.0,
            y: 0.0,
            w: 1200.0,
            h: 800.0,
        };
        let (x, _) = menu_origin((1100.0, 100.0), (220.0, 480.0), window);
        assert_eq!(x, 980.0, "the menu is not flush with the right edge");
        assert!(x < 1100.0, "the menu did not move at all");
        assert!(
            x + 220.0 <= 1200.0,
            "the menu still runs past the right edge"
        );
    }

    #[test]
    fn a_menu_that_fits_nowhere_is_pulled_inside_the_window() {
        // A window smaller than the menu: the origin is clamped so the panel is **inside**,
        // and the caller caps the rows. A menu drawn from a negative coordinate is drawn
        // partly off the left edge with no way to tell without a screenshot.
        let window = Band {
            x: 10.0,
            y: 20.0,
            w: 120.0,
            h: 100.0,
        };
        let (x, y) = menu_origin((15.0, 25.0), (220.0, 480.0), window);
        assert_eq!(x, 10.0, "the panel starts left of the window");
        assert_eq!(y, 20.0, "the panel starts above the window");
    }

    /// The bundled test face, for the tests that measure.
    ///
    /// A `Measurer` **borrows** its face — it holds `&fontdue::Font`, because the
    /// advances it answers are the face's — so a helper cannot load a font and
    /// hand back a measurer built from it: the font would be dropped with the
    /// return value. It returns the face and each test builds its own.
    fn test_font() -> fontdue::Font {
        let bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/mono-test.ttf"
        ))
        .expect("the bundled font");
        emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
    }

    #[test]
    fn the_panel_is_wide_enough_for_its_longest_label_and_key() {
        /// A row as the **painter** holds it: the catalogue's sentence for the
        /// table row's key. The table itself holds keys, so a layout test that
        /// measured the table would measure the durable names and not the words.
        struct TextRow {
            label: String,
            hint: Option<&'static str>,
        }
        impl MenuRow for TextRow {
            fn label(&self) -> &str {
                &self.label
            }
            fn hint(&self) -> Option<&str> {
                self.hint
            }
        }

        let settings = Settings::default();
        let cfg = crate::chrome::ChromeConfig::from_settings(&settings);
        let font = test_font();
        let meas = Measurer::new(&font, 13.0);
        let m = MenuMetrics::for_chrome(&cfg, &meas);
        let window = Band {
            x: 0.0,
            y: 0.0,
            w: 1200.0,
            h: 800.0,
        };
        let rows: Vec<TextRow> = ITEMS
            .iter()
            .map(|item| TextRow {
                label: english(item.label_key).to_string(),
                // The **painted** hint: the catalogue's words when the row has
                // them (`hint_key`), and the chord or the reason otherwise —
                // the same choice the painter makes (`chrome.rs`), so the
                // two gesture rows are measured by the words they draw.
                hint: item.hint_key.map(english).or(item.key).or(item.phase),
            })
            .collect();
        let layout = menu_layout((100.0, 100.0), &rows, m, &meas, window, None);
        assert_eq!(layout.hidden, 0, "the menu did not fit an 800 px window");
        // Every label starts inside the panel, and every key hint ends inside it too —
        // a key hint that runs past the edge is the one nobody notices until the menu is open.
        for (i, item) in rows.iter().enumerate() {
            let row = &layout.rows[i];
            let label_end = row.x + m.pad + meas.width(item.label());
            assert!(
                label_end <= row.x + row.w,
                "the label `{}` runs past the panel's right edge",
                item.label()
            );
            if let Some(key) = item.hint() {
                let key_start = row.x + row.w - m.pad - meas.width(key);
                assert!(
                    key_start >= label_end,
                    "the hint `{key}` of `{}` overlaps its label",
                    item.label()
                );
            }
        }
        // Every row whose column carries **words** draws them: the two gesture
        // rows hold their words in `hint_key`, and a layout that measured the
        // chord instead would not measure what the menu paints.
        for item in ITEMS.iter().filter(|item| item.hint_key.is_some()) {
            let row = rows
                .iter()
                .find(|row| row.label == english(item.label_key))
                .unwrap_or_else(|| panic!("the row `{}` is missing", item.label_key));
            // The row draws the **catalogue's words** for its gesture — not
            // the chord, and not nothing. Saying only "there is a hint" would
            // pass for a row that measured the wrong words.
            let hint_key = item.hint_key.expect("the row has a hint key");
            assert_eq!(
                row.hint,
                Some(english(hint_key)),
                "the row `{}` does not draw the catalogue's words for its gesture",
                item.label_key
            );
            // The **words** are the gesture's, and not the chord the row
            // would otherwise print: a hint column that fell back to the
            // chord would still be "a hint" and would still measure.
            assert_ne!(
                Some(english(hint_key)),
                item.key,
                "the row `{}` prints its chord where the gesture's words belong",
                item.label_key
            );
            // And the **other** catalogue holds a translation of those words:
            // the painter reads the row through the translator, so the words
            // in the column are the catalogue's in whatever language the
            // window speaks — not an English literal.
            let serbian = SERBIAN
                .get(hint_key)
                .unwrap_or_else(|| panic!("`{hint_key}` is not in the Serbian catalogue"));
            assert_ne!(
                serbian,
                english(hint_key),
                "the Serbian row for `{hint_key}` is the English one copied"
            );
        }
    }

    /// **The painted rows draw the catalogue's words** for the two gestures.
    ///
    /// The layout test above measures rows the test builds itself; this one
    /// reads the rows the **painter** builds (`chrome::context_menu_rows`), so
    /// a painter that drew the chord, or a literal, in the key column would
    /// fail here.
    #[test]
    fn the_painted_gesture_rows_draw_the_catalogues_words() {
        use crate::chrome::ContextMenuState;
        use crate::context_menu::MenuRow;

        let menu = ContextMenuState::with_rows((0.0, 0.0), Rows::Terminal);
        let painted = crate::chrome::context_menu_rows(&menu);

        let mut gestures = 0;
        for (i, item) in Rows::Terminal.items().iter().enumerate() {
            let Some(hint_key) = item.hint_key else {
                continue;
            };
            gestures += 1;
            let hint = painted[i]
                .hint()
                .unwrap_or_else(|| panic!("the row `{}` draws no hint", item.label_key));
            // The **catalogue's** words for that key — the English row, because
            // this binary speaks English (nothing here installs another
            // language) and the painter resolves the row through the
            // translator. The sentence is read out of the catalogue and not
            // written here, so the column holds the catalogue's words and not
            // a literal.
            assert_eq!(
                hint,
                english(hint_key),
                "the painted row `{}` does not draw the catalogue's words for its gesture",
                item.label_key
            );
            // The **words** are the gesture's, and not the chord the row would
            // otherwise print.
            assert_ne!(
                Some(hint),
                item.key,
                "the painted row `{}` prints its chord where the gesture's words belong",
                item.label_key
            );
            // And the words are **translatable**: the other catalogue holds a
            // translation of them, so what the column draws is the catalogue's
            // and not a literal.
            let serbian = SERBIAN
                .get(hint_key)
                .unwrap_or_else(|| panic!("`{hint_key}` is not in the Serbian catalogue"));
            assert_ne!(
                serbian,
                english(hint_key),
                "the Serbian row for `{hint_key}` is the English one copied"
            );
        }
        assert_eq!(gestures, 2, "the two gesture rows are the ones with words");
    }

    #[test]
    fn a_window_too_small_for_the_table_caps_the_rows_and_says_how_many_are_hidden() {
        let settings = Settings::default();
        let cfg = crate::chrome::ChromeConfig::from_settings(&settings);
        let font = test_font();
        let meas = Measurer::new(&font, 13.0);
        let m = MenuMetrics::for_chrome(&cfg, &meas);
        let tiny = Band {
            x: 0.0,
            y: 0.0,
            w: 400.0,
            h: 160.0,
        };
        let layout = menu_layout((10.0, 10.0), &ITEMS, m, &meas, tiny, None);
        assert!(
            layout.rows.len() < ITEMS.len(),
            "everything fitted into 160 px"
        );
        assert_eq!(layout.hidden, ITEMS.len() - layout.rows.len());
        assert!(layout.hidden > 0, "items were dropped and not counted");
        assert!(
            layout.panel.y >= tiny.y && layout.panel.y + layout.panel.h <= tiny.y + tiny.h,
            "the panel runs past the window: {:?} in {tiny:?}",
            layout.panel
        );
        // And the rows are still **hit-able**: a capped menu with 3 px rows would be a menu
        // nobody can click, which is worse than one missing an item.
        assert!(
            layout.rows.iter().all(|r| r.h >= 12.0),
            "a row is shorter than 12 px: {:?}",
            layout.rows
        );
    }

    #[test]
    fn the_settings_the_menu_would_want_are_not_hardcoded_in_the_painter() {
        // A smoke check that the metrics come from the chrome's density: two densities must
        // give two different row heights, or the density does nothing for the menu.
        // The schema's default is `comfortable`, so the second config has to be a
        // **different** density: asking the default against `comfortable` twice was
        // the same config and proved nothing.
        let settings = Settings::default();
        let comfortable = crate::chrome::ChromeConfig::from_settings(&settings);
        let mut compact = settings.clone();
        compact
            .set("ui.density", "compact")
            .expect("the enum accepts `compact`");
        let compact = crate::chrome::ChromeConfig::from_settings(&compact);
        let font = test_font();
        let meas = Measurer::new(&font, 13.0);
        let a = MenuMetrics::for_chrome(&comfortable, &meas);
        let b = MenuMetrics::for_chrome(&compact, &meas);
        assert!(a.row_h > 0.0 && b.row_h > 0.0, "a row height is zero");
        assert!(
            a.row_h > b.row_h,
            "the comfortable row ({}) is not taller than the compact one ({}): the \
             density does nothing for the menu",
            a.row_h,
            b.row_h
        );
        assert_eq!(
            a.height_for(ITEMS.len()),
            a.pad * 2.0 + a.row_h * ITEMS.len() as f32
        );
    }

    // -----------------------------------------------------------------------
    // The "Syntax highlighting" submenu
    // -----------------------------------------------------------------------

    /// The submenu's six **built-in** names, in the usual order, and every one of them
    /// a name the schema accepts.
    ///
    /// The second half is the important one: a submenu that offers a name the
    /// setting refuses is a menu with a row that cannot be chosen.
    ///
    /// The schema's list is **longer** than the submenu's — the eight
    /// `custom-…` names are in it — and that is right: a user definition is a
    /// **file**, and a file that is not there is not a row.
    #[test]
    fn the_submenu_offers_the_six_names_and_the_schema_accepts_every_one() {
        let items = built_in_items();
        let names: Vec<&str> = items.iter().map(|i| i.name).collect();
        assert_eq!(
            names,
            vec!["none", "standard", "unix-shell", "cisco", "perl", "sql"],
            "the menu order, and `none` first"
        );
        let allowed = emuterra_session::defaults::SYNTAX_NAMES;
        for name in &names {
            assert!(
                allowed.contains(name),
                "the submenu offers `{name}`, which `terminal.syntax` does not accept"
            );
        }
        // The schema's list is **longer** than the submenu's, and the names it
        // has that the submenu does not are exactly the eight user definitions.
        let extra: Vec<&str> = allowed
            .iter()
            .filter(|n| !names.contains(n))
            .copied()
            .collect();
        assert_eq!(
            extra,
            vec![
                "custom-1", "custom-2", "custom-3", "custom-4", "custom-5", "custom-6", "custom-7",
                "custom-8"
            ],
            "the names the setting accepts and the submenu does not offer are the eight user \
             definitions — and nothing else"
        );
    }

    /// The submenu opens **beside** the main menu, and to the **left** when
    /// there is no room on the right.
    ///
    /// The left-hand case is the one that needs a measurement: a submenu that
    /// opens off the right-hand edge of the screen is invisible, and "the
    /// submenu is off-screen" needs a screenshot to notice.
    #[test]
    fn the_submenu_opens_beside_the_main_menu_and_flips_when_there_is_no_room() {
        let main = Band {
            x: 300.0,
            y: 200.0,
            w: 220.0,
            h: 400.0,
        };
        let window = Band {
            x: 0.0,
            y: 0.0,
            w: 1200.0,
            h: 800.0,
        };
        let (x, y) = submenu_origin(&main, (200.0, 120.0), window);
        assert_eq!(x, 520.0, "the submenu is not beside the main menu");
        assert_eq!(y, 200.0, "the submenu's top is not the main panel's");

        // A main menu near the right-hand edge: the submenu has to open to the
        // **left** of it, not off the screen.
        let near = Band {
            x: 1000.0,
            y: 200.0,
            w: 220.0,
            h: 400.0,
        };
        let (x, _) = submenu_origin(&near, (200.0, 120.0), window);
        assert_eq!(
            x, 800.0,
            "the submenu did not flip to the left of the main menu"
        );
        assert!(
            x + 200.0 <= window.w,
            "the submenu still runs past the right-hand edge: {x} + 200 > {}",
            window.w
        );
    }

    /// The submenu's rows are **hit-able** and beside the main menu's.
    #[test]
    fn the_submenu_rows_are_beside_the_main_menu_and_tall_enough_to_click() {
        let settings = Settings::default();
        let cfg = crate::chrome::ChromeConfig::from_settings(&settings);
        let font = test_font();
        let meas = Measurer::new(&font, 13.0);
        let m = MenuMetrics::for_chrome(&cfg, &meas);
        let window = Band {
            x: 0.0,
            y: 0.0,
            w: 1200.0,
            h: 800.0,
        };
        let main = menu_layout((300.0, 200.0), &ITEMS, m, &meas, window, None);
        let items = built_in_items();
        let sub = submenu_layout(&main, m, &meas, window, &items, None);
        assert_eq!(sub.rows.len(), items.len());
        assert!(
            sub.rows.iter().all(|r| r.h >= 12.0),
            "a row is shorter than 12 px: {:?}",
            sub.rows
        );
        assert!(
            sub.panel.x >= main.panel.x + main.panel.w - 0.5,
            "the submenu is not beside the main menu: {:?} and {:?}",
            sub.panel,
            main.panel
        );
        // The panel is wide enough for the longest label **and** its dot.
        let longest = items
            .iter()
            .map(|i| meas.width(&i.label))
            .fold(0.0f32, f32::max);
        assert!(
            sub.panel.w >= m.pad * 2.0 + DOT_PX + m.key_gap + longest,
            "the submenu's panel is too narrow for its longest label: {} < {}",
            sub.panel.w,
            m.pad * 2.0 + DOT_PX + m.key_gap + longest
        );
    }

    /// A label longer than the window is **clamped**, so the panel's right
    /// edge is on the screen.
    ///
    /// A user's own definition can carry a long name, and a panel wider than
    /// the window is a panel whose edge is off the screen — and
    /// [`submenu_origin`] can move the panel but cannot shrink it.
    #[test]
    fn a_submenu_wider_than_the_window_is_clamped_to_it() {
        let settings = Settings::default();
        let cfg = crate::chrome::ChromeConfig::from_settings(&settings);
        let font = test_font();
        let meas = Measurer::new(&font, 13.0);
        let m = MenuMetrics::for_chrome(&cfg, &meas);
        let window = Band {
            x: 0.0,
            y: 0.0,
            w: 400.0,
            h: 800.0,
        };
        let main = menu_layout((300.0, 200.0), &ITEMS, m, &meas, window, None);
        let mut items = built_in_items();
        items.push(SyntaxItem {
            name: "custom-1",
            label: "a".repeat(400),
            swatch: None,
            mnemonic: None,
            mnemonic_byte: None,
        });
        let sub = submenu_layout(&main, m, &meas, window, &items, None);
        assert!(
            sub.panel.w <= window.w,
            "the panel is wider than the window: {} > {}",
            sub.panel.w,
            window.w
        );
        assert!(
            sub.panel.x + sub.panel.w <= window.x + window.w + 0.5,
            "the panel runs past the right-hand edge: {:?}",
            sub.panel
        );
    }

    /// The keyboard walks the submenu and wraps round, like the main menu.
    /// The keyboard starts **on the name in force**, so the first `Down` moves
    /// away from it and `Enter` confirms it — a submenu that opened on nothing
    /// would send the first `Down` to *None*, which is the row that turns the
    /// highlighting off.
    #[test]
    fn the_submenu_keyboard_wraps_round() {
        let items = built_in_items();
        let n = items.len();
        let mut s = Submenu::new(items, 1);
        assert_eq!(
            s.selected,
            Some(1),
            "the keyboard starts on the name in force"
        );
        assert_eq!(s.move_down(n), Some(2));
        assert_eq!(s.move_up(n), Some(1));
        assert_eq!(s.move_up(n), Some(0));
        assert_eq!(
            s.move_up(n),
            Some(n - 1),
            "the first `Up` goes to the last row"
        );
        // The **active** name is not moved by the keyboard: moving the keyboard
        // has not changed anything.
        assert_eq!(s.active, 1);
    }
}
