use super::*;

/// One tab's worth of window: a session and the label above it.
///
/// **Public** because a pane can leave one window and arrive in another:
/// the router takes it out of one window and gives it to another, and the
/// type has to be nameable for that. Its **fields stay private** — a pane
/// is the window's own, and a caller may neither read its session nor
/// change its identity.
pub struct Pane {
    /// The pane's **identity**.
    ///
    /// A number and not an index, because a tab is a **tree** of panes and a tree
    /// names its panes by identity: an index into a list would have to be renumbered
    /// every time a pane is closed, and a renumbering is how a focus ends up
    /// pointing at another pane. The identity is never reused in a process — see
    /// [`crate::pane_tree::PaneIds`].
    pub(super) id: crate::pane_tree::PaneId,
    pub(super) tab: PaneTab,
    pub(super) session: Session,
    /// The pane's **own** syntax definition, or `None` when it follows the
    /// window's global one.
    ///
    /// ## Why `Option` and not a `Definition`
    ///
    /// Because "nobody chose anything for this pane" and "somebody turned the
    /// highlighting off **in this pane**" are different facts, and the right-click
    /// submenu has to be able to say which one is true. A `Definition` named
    /// `none` is the second; `None` here is the first, and it is what makes the
    /// window's global `terminal.syntax` reach a pane that has no opinion of its
    /// own.
    ///
    /// It holds a **bookmark's** definition and the one a person picked at run
    /// time, and the two are the same field because the last one to write it wins
    /// — which is the stack's own rule.
    pub(super) syntax: Option<crate::syntax::Definition>,
    /// Where the pane came from — and **only** that.
    ///
    /// A **local program** or a **host**: the two ways a pane can come into
    /// being, and no field of either can carry a password, a passphrase, a
    /// host key, a working directory or a scrollback. The layout file is
    /// written from this field, so it is what makes "the file holds no secret"
    /// a property of the **type** and not a promise the writer remembers.
    ///
    /// It is set by whatever opened the pane, and a pane that cannot say where
    /// it came from is a pane the layout file cannot hold.
    pub(super) origin: emuterra_session::layout::PaneOrigin,
    /// The **target** the pane's session was opened with, when it was a
    /// connect.
    ///
    /// The whole target — host, port, user, password policy — and not the
    /// alias in [`Pane::origin`], because a quick-connect `user@127.0.0.1:2222`
    /// has no alias to dial again: the reconnect, the retry of a failed connect
    /// and the SFTP side panel all start from this one value. It is **not**
    /// written to the layout file (a secret has no place there, and the
    /// origin's alias is what the file holds).
    pub(super) target: Option<crate::connect::ConnectTarget>,
    /// Where the **Retry / Reconnect button** of a failed or ended session is
    /// drawn in the pane's grid: a real button, not
    /// only the `R` / `Enter` keys and a line of text. `None` while connected.
    pub(super) retry_button: Option<RetryButton>,
    /// Whether the pane has **said** that its serial device is gone.
    ///
    /// The sentence is written **once** and the button is drawn once, so this
    /// is the flag that says "the pane has already said it" — a pane that
    /// said it every frame would fill its own scrollback with the sentence
    /// (QA5C).
    pub(super) serial_gone: bool,
    /// Whether the pane has **said** that its serial log stopped.
    ///
    /// The sentence goes on the strip and not into the pane's own grid, and it
    /// is said **once**: a strip that changed every frame would be a strip
    /// that never rests.
    pub(super) serial_log_said: bool,
    /// The link-loss reason and retry schedule for a dropped SSH session.
    pub(super) reconnect: Option<crate::reconnect::ReconnectState>,
    /// The **identity of the tree row** this pane was opened from, when the
    /// row is not a host.
    ///
    /// A **host** pane carries its alias in [`Pane::origin`], and that is the
    /// identity. A **serial** pane has no alias — its origin is the local
    /// shell, because a device is not a host — and the row it came from is
    /// named by its label. The label is **captured here**, when the pane is
    /// opened, because the tab's title is a thing a person may change: a
    /// renamed tab must not lose the device it was opened for.
    pub(super) identity: Option<String>,
    /// The **tunnels** this pane's session started — the forwards of the host's
    /// own configuration.
    ///
    /// They are the **session's**, and the pane is what stops them: a forward
    /// that outlived the session that asked for it would be a service nobody
    /// owns.
    pub(super) forward_tunnels: Vec<emuterra_tunnels::TunnelId>,
}

/// The cells of a dead pane's **Retry / Reconnect button**: a viewport row and
/// the columns `[col_start, col_end)` it covers.
///
/// The button is drawn into the grid (bold white on blue, the label padded
/// with a space either side) and a click on those cells is the same action as
/// `R` / `Enter` / `Space` on the focused pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RetryButton {
    /// The label's row; the padding rows above and below are part of the button.
    pub(super) row: u16,
    pub(super) col_start: u16,
    pub(super) col_end: u16,
    /// The sentence and the label the pane was written from, so a pane the app
    /// wrote itself (failed connect, restored placeholder) is word-wrapped again
    /// when its width changes. `None` for an ended live session, whose grid
    /// holds the program's own output.
    pub(super) source: Option<(String, String)>,
}

/// Word-wraps the app's own pane text (lines separated by `\r\n`, a line's leading
/// spaces kept as its indent) to `cols` columns, so a sentence never breaks in
/// the middle of a word.
pub(super) fn wrap_pane_text(text: &str, cols: u16) -> String {
    let width = (cols as usize).saturating_sub(1).max(8);
    let mut out: Vec<String> = Vec::new();
    for line in text.split("\r\n") {
        let indent: String = line.chars().take_while(|c| *c == ' ').collect();
        let body = line.trim_start_matches(' ');
        if body.is_empty() {
            out.push(line.to_string());
            continue;
        }
        let mut current = indent.clone();
        let mut has_word = false;
        for word in body.split(' ') {
            let used = current.chars().count();
            let w = word.chars().count();
            if has_word && used + 1 + w > width {
                out.push(std::mem::replace(&mut current, indent.clone()));
                has_word = false;
            }
            if has_word {
                current.push(' ');
            }
            current.push_str(word);
            has_word = true;
        }
        out.push(current);
    }
    out.join("\r\n")
}

/// The time one frame's pump of the panes may take: the pane in front gets this
/// much, and the background panes share the same again, round-robin.
pub(super) const PUMP_BUDGET: std::time::Duration = std::time::Duration::from_millis(8);
impl Pane {
    pub(super) fn new(
        id: crate::pane_tree::PaneId,
        session: Session,
        title: String,
        syntax: Option<crate::syntax::Definition>,
        origin: emuterra_session::layout::PaneOrigin,
    ) -> Self {
        // The tab strip draws the **kind's** icon beside the title, and the kind is a
        // fact about the session rather than about the tab — so it is asked of the
        // session here, once, and the painter never has to know what an SSH connection
        // is.
        //
        // A **serial device** is the third kind, and it is asked of the session too: the
        // session's transport knows it is a device, and a device on this machine is
        // neither an SSH session nor a local shell.
        let kind = if session.serial_status().is_some() {
            crate::chrome::SessionKind::Serial
        } else if session.is_remote() {
            crate::chrome::SessionKind::Remote
        } else {
            crate::chrome::SessionKind::Local
        };
        // The **identity of the tree row** this pane was opened from: a host
        // pane carries its alias in its origin, and a serial pane carries the
        // row's label — captured **here**, because the tab's title is a thing
        // a person may change.
        let identity = if kind == crate::chrome::SessionKind::Serial {
            Some(title.clone())
        } else {
            None
        };
        Self {
            id,
            tab: PaneTab {
                title,
                kind,
                // A pane exists only once its session is **open**: the connection is made
                // on a worker thread and the pane is added when it finishes
                // (`collect_opened_inner`), so there is no state in which a tab is drawn
                // for a session that has not answered. The bottom bar's dot is where
                // "connecting" and "failed" are said, because those are states of the
                // *request*, and a request is not a tab.
                connected: true,
            },
            session,
            syntax,
            origin,
            target: None,
            retry_button: None,
            serial_gone: false,
            serial_log_said: false,
            reconnect: None,
            identity,
            forward_tunnels: Vec::new(),
        }
    }
}
impl TerminalApp {
    /// The **active** pane's session, once the loop has started.
    ///
    /// The active one and not the first: with several tabs open, "the session" is
    /// ambiguous, and a caller that meant the first would be wrong in a way that only
    /// shows up once a second tab exists.
    pub fn session(&self) -> Option<&Session> {
        self.active_pane().map(|p| &p.session)
    }

    /// How many tabs are open.
    pub fn pane_count(&self) -> usize {
        self.panes.len()
    }

    /// The host name each pane was opened for (`None` for a local pane), in pane
    /// order — what a split to a bookmark is checked against.
    pub fn pane_host_names(&self) -> Vec<Option<String>> {
        self.panes
            .iter()
            .map(|p| p.origin.host_name().map(str::to_string))
            .collect()
    }

    /// Which **tab** the window is showing, as an index into
    /// [`crate::tabs::tab_list`].
    ///
    /// `0` is Home whenever [`Self::home_tab`] is on, which is why this is not the
    /// same number as [`Self::active_index`] and why a pane is only ever reached
    /// through that one.
    pub fn active_tab(&self) -> usize {
        self.active_tab
    }

    /// Which **pane** the window is showing and the keyboard is going to.
    ///
    /// ## Why `Option` and not a `usize`
    ///
    /// Because the Home tab shows **no pane**, and the honest way to say that is
    /// `None`. A `usize` would have to invent one: `0` would be a lie the moment there
    /// is a session behind it — the window would claim pane 0 is showing while the
    /// person is looking at a start page — and a test asserting "pane 0 is showing"
    /// would pass against a window that is showing nothing at all.
    pub fn active_index(&self) -> Option<usize> {
        self.active_pane_index()
    }

    /// The pane the active tab holds, read **through** the tab's tree.
    ///
    /// The one function in this module that turns a tab into a pane, and every
    /// `self.panes[self.active]` the window used to have now goes through it.
    ///
    /// ## Why the tree and not the tab list
    ///
    /// Because a tab holds a **tree** of panes, and the pane the keyboard goes to
    /// is the tab's **focused** pane — a fact the tab holds and the window asks
    /// for.
    pub fn active_pane_index(&self) -> Option<usize> {
        // The **page's tab owns no session**, and the terminal behind it does —
        // the pane the person was looking at when the page opened. It is an
        // **identity**, so a tab closed while the page was open cannot hand this
        // answer to another session, and it falls through to the ordinary path
        // when it has gone.
        //
        // The one helper answers for **every** page: a page that did not answer
        // here would trap the keyboard, and the key the person typed would be
        // **dropped** instead of reaching the shell behind it.
        if let Some(id) = self.page_behind() {
            if let Some(index) = self.pane_index_of(id) {
                return Some(index);
            }
        }
        let tab = self.tabs.get(self.active_session_tab()?)?;
        self.pane_index_of(tab.focused)
    }
}
impl TerminalApp {
    /// Writes to a pane by index, as the keyboard would.
    ///
    /// For the same reason [`TerminalApp::tick`] exists: "the keyboard goes to the
    /// pane a person is looking at" and "a background pane still runs" are both
    /// properties of this struct, and both need a way to be checked without a window.
    pub fn write_to_pane(&mut self, index: usize, bytes: &[u8]) {
        let _ = self.write_bytes_to_pane(index, bytes);
    }

    /// Whether a pane's grid contains `text` on any row.
    ///
    /// A substring over the whole grid, which is what a shell's output is: not one
    /// cell at a time, and not a row the test guessed.
    pub fn pane_contains(&self, index: usize, text: &str) -> bool {
        let Some(pane) = self.panes.get(index) else {
            return false;
        };
        let snapshot = emuterra_termcore::Snapshot::of(pane.session.terminal().grid());
        snapshot.lines.iter().any(|line| {
            let row: String = line.cells.iter().map(|c| c.text.as_str()).collect();
            row.contains(text)
        })
    }

    /// One pane's screen, as the renderer would be handed it.
    ///
    /// The companion of [`TerminalApp::pane_contains`] and the reason that one
    /// exists: a test that wants to ask about a **cell** needs the `Snapshot`, and
    /// the draw path cannot lend it out — it builds its own snapshots inside
    /// `draw` precisely so the borrows work, and a second borrower here would
    /// undo that. `None` for a pane that is not there, which is a closed index
    /// rather than an empty screen: they are different facts and a caller asking
    /// for pane 7 of 2 has a bug.
    pub fn pane_snapshot(&self, index: usize) -> Option<emuterra_termcore::Snapshot> {
        self.panes
            .get(index)
            .map(|p| emuterra_termcore::Snapshot::of(p.session.terminal().grid()))
    }

    /// Every pane's grid size, in cells.
    pub fn pane_sizes(&self) -> Vec<(u16, u16)> {
        self.panes
            .iter()
            .map(|p| {
                let g = p.session.terminal().grid();
                (g.cols(), g.rows())
            })
            .collect()
    }
}
impl TerminalApp {
    /// The sentence a pane that is **not connected** shows: what happened to
    /// `name`, and the keys that dial again.
    pub(super) fn dead_pane_text(headline: String) -> String {
        format!("\r\n  {headline}\r\n  {}\r\n", tr!("session.retry-hint"))
    }

    /// Writes a dead pane's sentence **and its button** into `session`, and says
    /// where the button is. The button is drawn at the cursor, so its cells are
    /// read back from the grid rather than counted from the text above it.
    pub(super) fn write_dead_pane(
        session: &mut Session,
        headline: String,
        button_label: String,
        style: PaneButtonStyle,
    ) -> Option<RetryButton> {
        Self::write_pane_button(session, Self::dead_pane_text(headline), button_label, style)
    }
}
impl TerminalApp {
    /// How many lines the **active** pane has in its scrollback.
    ///
    /// The number a menu item reports and a test checks. Active and not per-pane,
    /// because that is the question both ask: "how much history is behind this
    /// window".
    pub fn active_scrollback_len(&self) -> usize {
        self.active_pane()
            .map(|p| p.session.terminal().scrollback_len())
            .unwrap_or(0)
    }

    /// How many **bytes** the active pane's scrollback holds.
    pub fn active_scrollback_bytes(&self) -> usize {
        self.active_pane()
            .map(|p| p.session.terminal().scrollback().memory_bytes())
            .unwrap_or(0)
    }

    /// Puts the scrollback's last fault on the status strip, **once**.
    ///
    /// The history knows what went wrong, and the strip is where a person
    /// looks. The fault is said when it **appears** — a fault that is still
    /// there in the next frame must not overwrite the sentence a person asked
    /// for.
    pub(super) fn say_the_scrollback_fault(&mut self) -> bool {
        let fault = self
            .active_pane()
            .and_then(|p| p.session.terminal().scrollback().note());
        if fault == self.last_scrollback_fault {
            return false;
        }
        self.last_scrollback_fault = fault.clone();
        if let Some(fault) = fault {
            self.note = fault;
            return true;
        }
        false
    }

    /// Fills the active pane's scrollback with `lines` lines of output.
    ///
    /// ## What it is for
    ///
    /// This is the product's own way of producing them — the lines go through
    /// the **same terminal** a program's output goes through, so what is
    /// measured is the history the window really keeps.
    ///
    /// ## Why the text is written in chunks
    ///
    /// Because a million lines as **one string** is 100 MB of text on its own,
    /// and the measurement would then be a measurement of the string. The
    /// chunks are written one at a time and dropped, so the only thing that
    /// stays is the history.
    ///
    /// Returns how many lines the scrollback holds afterwards.
    pub fn fill_scrollback(&mut self, lines: usize) -> usize {
        /// How many lines one chunk holds.
        const CHUNK: usize = 4096;
        let mut written = 0usize;
        while written < lines {
            let count = CHUNK.min(lines - written);
            let text = crate::session::scrollback_corpus(written, count);
            let bytes = emuterra_termcore::onlcr(&text);
            let Some(session) = self.active_session_mut() else {
                break;
            };
            session.terminal_mut().advance(bytes.as_bytes());
            written += count;
        }
        self.active_scrollback_len()
    }
}
impl Pane {
    /// The **identity** of the session this pane holds — the name the tree
    /// row and the pane are matched by.
    ///
    /// A **host** pane's identity is the **alias** it was opened for, and it
    /// lives in the pane's origin — the same fact the layout file is written
    /// from. A **serial** pane has no alias, and its identity is the row's
    /// label, captured when the pane was opened.
    ///
    /// A **local** shell has none: it is not a row of the tree, and a local
    /// pane must never light a host's dot.
    pub(super) fn session_identity(&self) -> Option<&str> {
        self.origin.host_name().or(self.identity.as_deref())
    }
}
impl TerminalApp {
    /// The pane the keyboard goes to.
    pub(super) fn active_pane(&self) -> Option<&Pane> {
        self.panes.get(self.active_pane_index()?)
    }

    /// The active **session**, mutably — what a caller drives a shell through.
    ///
    /// `Pane` is a private struct on purpose, so this and not `active_pane_mut` is what a
    /// caller outside the crate gets. Making `active_pane_mut` public
    /// would not compile from an integration test for exactly that reason, and would have leaked
    /// the pane's private fields if it did.
    pub fn active_session_mut(&mut self) -> Option<&mut Session> {
        let p = self.active_pane_index()?;
        self.panes.get_mut(p).map(|pane| &mut pane.session)
    }

    /// The active session, as the window's own methods see it.
    pub fn active_session(&self) -> Option<&Session> {
        self.active_pane().map(|p| &p.session)
    }

    pub(super) fn active_pane_mut(&mut self) -> Option<&mut Pane> {
        let p = self.active_pane_index()?;
        self.panes.get_mut(p)
    }
}
impl TerminalApp {
    /// Whether a pane is drawing the **alternate screen** — `modes.rs`'s own flag,
    /// read through its grid rather than remembered by the window.
    ///
    /// A separate function because `highlight` needs it and taking `&Grid` here
    /// would be a borrow of a pane through `self` in the middle of the draw, which
    /// is exactly the borrow `draw`'s comment spends forty lines working around.
    pub fn pane_is_alt_screen(&self, pane: usize) -> bool {
        self.panes
            .get(pane)
            .is_some_and(|p| p.session.terminal().grid().modes().alt_screen)
    }
}

/// How the button a not-connected pane draws into its grid looks.
///
/// The grid can only show colours, so the product's primary button (the theme's
/// `accent` fill with `text_on_accent` on it) is written as the cells' colours;
/// the cells are also `inverse`, which is what the hit test and the tests know a
/// button by.
#[derive(Clone, Copy, Debug)]
pub(super) struct PaneButtonStyle {
    accent: [u8; 3],
    on_accent: [u8; 3],
    /// Whether the pane's caret is hidden: a pane that is only a sentence and a
    /// button has nothing to type into.
    pub(super) hide_cursor: bool,
}

impl PaneButtonStyle {
    pub(super) fn of(chrome: &ChromeConfig, hide_cursor: bool) -> Self {
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let rgb = |c: [f32; 4]| [byte(c[0]), byte(c[1]), byte(c[2])];
        Self {
            accent: rgb(chrome.accent),
            on_accent: rgb(chrome.text_on_accent),
            hide_cursor,
        }
    }

    /// The SGR parameters: bold, reverse, and the two colours swapped for it.
    pub(super) fn sgr(self) -> String {
        format!(
            "1;7;38;2;{};{};{};48;2;{};{};{}",
            self.accent[0],
            self.accent[1],
            self.accent[2],
            self.on_accent[0],
            self.on_accent[1],
            self.on_accent[2]
        )
    }
}
