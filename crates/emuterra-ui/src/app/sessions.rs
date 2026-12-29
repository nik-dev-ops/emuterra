use super::*;

impl TerminalApp {
    /// Writes `text`, then a drawn button labelled `button_label`, into `session`, and
    /// says where the button is. The one drawing of a pane's button: the failed pane,
    /// the ended pane and the **restored placeholder** share it.
    pub(super) fn write_pane_button(
        session: &mut Session,
        text: String,
        button_label: String,
        style: PaneButtonStyle,
    ) -> Option<RetryButton> {
        let cols = session.terminal().grid().cols();
        let source = Some((text.clone(), button_label.clone()));
        // The button is **three rows tall**: a reversed padding row above and below the label's
        // row. The font's glyphs (a `y`, a `g`) reach below the cell's last pixel row, and a
        // one-row reverse-video button cut them off at the bottom edge.
        let label = format!(" {button_label} ");
        let width = label.chars().count() as u16;
        let blank = " ".repeat(width as usize);
        let paint = style.sgr();
        let text = format!(
            "{}\r\n  \x1b[{paint}m{blank}\x1b[0m\r\n  ",
            wrap_pane_text(&text, cols)
        );
        session.terminal_mut().advance(text.as_bytes());
        let at = session.terminal().grid().cursor();
        // The button is the product's **primary button**: the theme's `accent`
        // fill with `text_on_accent` on it. Reverse video swaps the two, so the
        // fill is the colour given as the *foreground* and the label's colour the
        // *background*; the cells stay `inverse`, which is what the hit test and
        // the tests recognise a button by.
        session.terminal_mut().advance(
            format!("\x1b[{paint}m{label}\x1b[0m\r\n  \x1b[{paint}m{blank}\x1b[0m\r\n").as_bytes(),
        );
        // Read back after the writes: they may have scrolled a grid whose cursor was at the bottom.
        let end = session.terminal().grid().cursor().row;
        if style.hide_cursor {
            // A pane that is not connected has nothing to type into: a blinking
            // caret under the button read as a live, blank terminal.
            session.terminal_mut().advance(b"\x1b[?25l");
        }
        Some(RetryButton {
            row: end.saturating_sub(2),
            col_start: at.col,
            col_end: at.col + width,
            source,
        })
    }

    /// A connect that failed becomes a **tab** that says so.
    ///
    /// A restored host pane that was waiting for the answer shows it in its own
    /// pane; any other connect opens a new tab, which the person sees at once.
    /// The pane keeps the **target**, so `R` (or `Enter`) dials the same thing
    /// again.
    pub(super) fn show_connect_failure(
        &mut self,
        name: &str,
        reason: &str,
        target: Option<crate::connect::ConnectTarget>,
        title: Option<String>,
    ) {
        // What the person typed, spelled out: `user@host:port`, so a refused
        // port is **named** and not dropped with the alias.
        let (address, bookmark) = crate::connect::failure_target(target.as_ref(), name);
        let headline = match bookmark {
            Some(bookmark) => tr!(
                "session.connect-failed-bookmark",
                "target" => address.as_str(),
                "name" => bookmark.as_str()
            ),
            None => tr!("session.connect-failed", "name" => address.as_str()),
        };
        let mut session = Session::placeholder(RESTORED_PANE_COLS, RESTORED_PANE_ROWS);
        let button = Self::write_dead_pane(
            &mut session,
            format!("{}\r\n  {}", headline, reason),
            tr!("session.retry-button"),
            PaneButtonStyle::of(&self.chrome, true),
        );
        let shown;
        // The pane that was waiting for this answer, by **identity** and
        // resolved to an index now. A pane that was closed while its connect
        // was in flight is **gone**: the answer is dropped, and no tab is opened
        // in its place (CODE-A-1).
        let placeholder = match self.take_placeholder_for(name) {
            Some(id) => match self.pane_index_of(id) {
                Some(index) => Some(index),
                None => return,
            },
            None => None,
        };
        match placeholder {
            Some(index) => {
                shown = Some(index);
                if let Some(pane) = self.panes.get_mut(index) {
                    pane.session = session;
                    pane.retry_button = button;
                    pane.tab.connected = false;
                    pane.target = target;
                }
                self.applied = Vec::new();
            }
            None => {
                let origin = match &target {
                    Some(target) => emuterra_session::layout::PaneOrigin::Host {
                        name: target.name.clone(),
                        port: target.port,
                        user: target.user.clone(),
                    },
                    None => emuterra_session::layout::PaneOrigin::host(name),
                };
                self.add_pane(session, title.unwrap_or_else(|| name.to_string()));
                shown = self.panes.len().checked_sub(1);
                if let Some(pane) = self.panes.last_mut() {
                    pane.origin = origin;
                    pane.tab.connected = false;
                    pane.tab.kind = crate::chrome::SessionKind::Remote;
                    pane.target = target;
                    pane.retry_button = button;
                }
                self.note_layout_change();
            }
        }
        // The plate was written at the placeholder's size and its source was recorded only
        // now, **after** the pane was resized to the window's grid, so nothing rewrote it
        // at the final width. Forget what was applied and apply again:
        // the plate is laid out at its final size on the first frame.
        if let Some(index) = shown {
            if let Some(applied) = self.applied.get_mut(index) {
                *applied = (0, 0);
            }
        }
        let size = self.size_now();
        if size != (0, 0) {
            self.apply_size(size);
        }
        self.request_redraw();
    }

    /// A tab is closed: the credential its session authenticated with is
    /// forgotten (and zeroized) - unless another open pane dialled the same
    /// target. It lived in memory only, for the life of the tab.
    pub(super) fn release_credential_of(&self, closed: &Pane) {
        let (Some(cache), Some(target)) = (self.credential_cache.as_ref(), closed.target.as_ref())
        else {
            return;
        };
        let label = crate::connect::credential_label(target);
        let shared = self.panes.iter().any(|pane| {
            pane.target
                .as_ref()
                .is_some_and(|t| crate::connect::credential_label(t) == label)
        });
        if !shared {
            cache.release(&label);
        }
    }

    /// A live remote session whose channel closed: the pane says so and offers the
    /// reconnect.
    ///
    /// `connected` goes down, the grid gets the notice, and `R` or `Enter` dials the same
    /// target again.
    pub(super) fn mark_session_stopped(&mut self, index: usize) {
        // The **bookmark's** tunnels are the session's: they stop with
        // it.
        if let Some(owner) = self.panes.get(index).map(|pane| pane.id) {
            self.stop_bookmark_tunnels(owner);
        }
        let base_ms = self.settings.int_or_default("ssh.reconnect_base_ms").max(1) as u64;
        let max_ms = self.settings.int_or_default("ssh.reconnect_max_ms").max(1) as u64;
        if let Some(owner) = self.panes.get(index).map(|pane| pane.id) {
            self.stop_queue_worker_for_owner(owner);
            // The **forwards of the configuration** are the session's, and the
            // session is over: they stop with it.
            self.stop_config_forwards(owner);
        }
        let style = PaneButtonStyle::of(&self.chrome, false);
        let Some(pane) = self.panes.get_mut(index) else {
            return;
        };
        pane.tab.connected = false;
        pane.reconnect = Some(crate::reconnect::ReconnectState::disconnected(
            pane.session
                .eof_reason()
                .map(str::to_string)
                .unwrap_or_else(|| tr!("session.disconnected-reason").to_string()),
            std::time::Instant::now(),
            base_ms,
            max_ms,
        ));
        // A program that ended by itself (`exit`) was not a lost link: the
        // pane offers the reconnect and waits.
        if let Some(state) = pane.reconnect.as_mut() {
            state.dismissed = pane.session.exit_status().is_some();
        }
        let headline = tr!("session.stopped", "name" => pane.tab.title.as_str());
        pane.retry_button = Self::write_dead_pane(
            &mut pane.session,
            headline,
            tr!("session.reconnect-button"),
            style,
        );
        if let Some(button) = pane.retry_button.as_mut() {
            button.source = None;
        }
        let title = pane.tab.title.clone();
        self.note = tr!("session.stopped-note", "name" => title.as_str());
        self.request_redraw();
    }
}
impl TerminalApp {
    /// **Opens a pane's device again** — the person's *Reconnect*.
    ///
    /// `false` when the pane is not a device's pane: the answer for a host
    /// pane is [`Self::connect_placeholder`], and the two are told apart by
    /// the session itself.
    pub(super) fn reconnect_pane(&mut self, index: usize) -> bool {
        let Some(pane) = self.panes.get(index) else {
            return false;
        };
        let Some(status) = pane.session.serial_status() else {
            return false;
        };
        if status.connected {
            return false;
        }
        let port = status.port.clone();
        let outcome = self
            .panes
            .get_mut(index)
            .map(|pane| pane.session.reconnect())
            .unwrap_or_else(|| {
                Err(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "the pane is gone",
                ))
            });
        match outcome {
            Ok(()) => {
                if let Some(pane) = self.panes.get_mut(index) {
                    pane.serial_gone = false;
                    pane.retry_button = None;
                    pane.tab.connected = true;
                    let sentence = format!(
                        "\r\n  {}\r\n",
                        tr!("serial.device-back", "port" => port.as_str())
                    );
                    pane.session.terminal_mut().advance(sentence.as_bytes());
                }
                self.note = tr!("serial.device-back-note", "port" => port.as_str()).to_string();
                self.request_redraw();
                true
            }
            Err(why) => {
                let reason = why.to_string();
                self.note = tr!(
                    "serial.reconnect-failed",
                    "port" => port.as_str(),
                    "reason" => reason.as_str()
                )
                .to_string();
                self.request_redraw();
                false
            }
        }
    }

    /// The **Reconnect** of a pane whose device went away — `R`, `Enter` or
    /// `Space` on the focused pane.
    ///
    /// The keys are the ones the dead pane's own sentence names, so the
    /// keyboard and the button are the same door.
    pub(super) fn serial_reconnect_press(&mut self, key: Key) -> bool {
        let asks = match key.code {
            emuterra_termcore::KeyCode::Enter => true,
            emuterra_termcore::KeyCode::Char(c) => c.eq_ignore_ascii_case(&'r') || c == ' ',
            _ => false,
        };
        if !asks || key.ctrl || key.alt {
            return false;
        }
        let Some(index) = self.active_pane_index() else {
            return false;
        };
        let Some(pane) = self.panes.get(index) else {
            return false;
        };
        let Some(status) = pane.session.serial_status() else {
            return false;
        };
        if status.connected {
            return false;
        }
        // The key is **consumed** even when the device did not come back: the
        // pane is waiting for a reconnect and not for a shell.
        self.reconnect_pane(index);
        true
    }
}
impl TerminalApp {
    /// Marks the tree rows whose session is **open**.
    ///
    /// ## Why the window does this and not the caller
    ///
    /// Because the tree is the **caller's** — the window owns no file — and
    /// the **panes** are the window's. Which sessions are open is the window's
    /// own fact, and a caller that had to keep the two in step would have to
    /// be told every time a tab opened or closed.
    ///
    /// ## Only the **session** rows
    ///
    /// Because a local row's dot says something else — the local shell is
    /// running — and overwriting it here would take that meaning away. A
    /// **serial** row is a session of the second kind: it opens a device and
    /// its label is the device's, so the dot says the same thing there as it
    /// says for a host.
    ///
    /// ## The **identity**, and not the title
    ///
    /// Because a title is a thing a person may change: renaming a tab used
    /// to make its session **disappear** from the host's row, and naming a
    /// second tab after a host used to make the row point at the **wrong**
    /// pane. The identity is the **alias** the pane was opened for (the
    /// pane's own origin) or the **device** it was opened for — a name that
    /// does not change when the tab is renamed.
    ///
    /// A pane that is **not connected** does not light a row: a session that
    /// ended is not open, and a row that says it is would be a lie the tree
    /// tells on its own.
    pub(super) fn mark_open_rows(&mut self) {
        let open: Vec<String> = self
            .panes
            .iter()
            .filter(|pane| pane.tab.connected)
            .filter_map(|pane| pane.session_identity().map(str::to_string))
            .collect();
        for row in &mut self.tree {
            if matches!(row.kind, chrome::RowKind::Session | chrome::RowKind::Serial) {
                row.connected = open.iter().any(|identity| identity == &row.label);
            }
        }
    }

    /// The **live dot** of a tree row was clicked.
    ///
    /// It jumps to the session's tab — the one the person was last looking
    /// at, when the host is open in several — and it does not open a second
    /// session: the dot says the session is already there.
    ///
    /// ## Why the **identity** and not the session's kind
    ///
    /// Because the tree row's label is the name the session was opened under,
    /// and that name is what the pane carries — as its **identity**, not as
    /// its title. A pane that is not remote is titled with its own name — a
    /// local shell's tab is not a host's row — so the two cannot meet by
    /// accident, and a rule that asked for a *kind* would need a second fact
    /// the window does not have.
    ///
    /// ## Which one, when the host is open twice
    ///
    /// The pane of the **active tab** when it is one of them — that is the
    /// session the person is looking at — and otherwise the **last** one
    /// opened. Both are facts the window has, and neither of them is the
    /// title.
    pub(super) fn activate_session_of_row(&mut self, row: usize) -> bool {
        let Some(tree_row) = self.tree.get(row) else {
            return false;
        };
        let label = tree_row.label.clone();
        let Some(pane) = self.pane_of_tree_row(&label) else {
            self.note = tr!("status.label-not-open", "label" => &label.to_string());
            return false;
        };
        self.select_row(row);
        // The **tab** that holds the session, and the session as that tab's focused
        // pane: a session may live in a tab beside other panes, and the dot jumps
        // to the session itself.
        let id = self.panes[pane].id;
        if let Some(index) = self.session_tab_of_pane(pane) {
            if let Some(tab) = self.tabs.get_mut(index) {
                tab.focused = id;
            }
            self.note_active_tab(crate::tabs::tab_of_session(self.home_tab(), index));
            // Jumping to a session may land on a tab the strip has scrolled
            // away from.
            self.scroll_active_tab_into_view();
        }
        self.request_redraw();
        true
    }

    /// The **pane** a tree row's live dot stands for.
    ///
    /// The row's **label** is matched against the panes' **identities** — the
    /// alias a host pane was opened for, the device a serial pane was opened
    /// for — and never against their titles: a renamed tab keeps its session,
    /// and a second tab named after a host does not steal the row.
    ///
    /// A pane that is **not connected** is not there: a session that ended
    /// leaves no dot to click.
    ///
    /// When the host is open in **several** panes, the one of the **active
    /// tab** wins — that is the session the person is looking at — and the
    /// **last** one opened is the answer otherwise.
    pub(super) fn pane_of_tree_row(&self, label: &str) -> Option<usize> {
        let mut candidates = self
            .panes
            .iter()
            .enumerate()
            .filter(|(_, pane)| pane.tab.connected && pane.session_identity() == Some(label))
            .map(|(index, _)| index);
        let first = candidates.next()?;
        let mut chosen = first;
        for index in candidates {
            chosen = index;
        }
        if let Some(active) = self.active_pane_index() {
            if self
                .panes
                .get(active)
                .is_some_and(|pane| pane.tab.connected && pane.session_identity() == Some(label))
            {
                return Some(active);
            }
        }
        Some(chosen)
    }

    /// Adds a tab and shows it.
    ///
    /// **The new pane is the active one**, because the person clicked it in order to
    /// look at it. Opening a session in a background tab means the click appears to do
    /// nothing.
    ///
    /// ## Why it is `pub`
    ///
    /// Because the window's **isolation** of a failing pane is a claim about a
    /// pane that is not a local shell and not an SSH channel: a session whose
    /// reader fell over. A test has to be able to put such a pane in a window
    /// beside a healthy one, and a pane the window cannot be given is a pane no
    /// test can make.
    pub fn add_pane(&mut self, session: Session, title: String) {
        // The kind is asked of the **session**: a session that is a device is
        // a serial one, a session that is remote is an SSH session and a
        // session that is neither is a local shell.
        let mut session = session;
        session
            .terminal_mut()
            .set_output_scroll(self.scroll_on_output);
        // The name is resolved **here**, when the pane is opened, and not at
        // start-up: a window that compiled every bookmark's word lists would
        // pay for all of them to highlight the one pane a person opened.
        let syntax = self
            .bookmark_syntax
            .get(&title)
            .and_then(|name| crate::syntax::Definition::by_name(name));
        // The **sealed startup macro** of the bookmark this session belongs
        // to. A pane exists only once its session is **open**, so this is the
        // point where the session has authenticated and the macro may run. The
        // macro is opened **before** the pane is pushed — the playback names
        // the pane by its **identity**, which is allocated before the pane is
        // there (CODE-A-3).
        let startup = self.open_startup_macro(&title);
        // The pane's **identity**: a tab's tree names its panes by identity, and
        // an identity is never reused in a process.
        let id = self.pane_ids.allocate();
        // The pane's **origin**: where it came from, and **only** that — a
        // remote session came from a host and a local one from the shell. The
        // layout file is written from this.
        let origin = origin_of(&session, &title);
        self.panes
            .push(Pane::new(id, session, title.clone(), syntax, origin));
        // A new session opens in a **tab of its own**: the tab holds one pane,
        // and a cut made in it adds a pane to **this** tab rather than a tab
        // of its own.
        self.tabs.push(Tab::of_one(id, self.tab_ids.allocate()));
        // The new pane's grid is the **window's**, and not the size the connect asked
        // for.
        //
        // ## Why this line exists, and what the photograph showed
        //
        // An SSH session is opened at a fixed 80x24 — the size `connect` asks for —
        // and `apply_size` is called on a **resize**, on a split, on a sidebar drag
        // and on a collapse. None of those happens when a session arrives, so the
        // pane kept the 80 columns it was born with while the window's grid was 44:
        // the remote's rows were drawn **past the window's right edge** and cut off,
        // and the remote PTY was told the wrong size.
        //
        // It was found by the photograph of the open session: the greeting the
        // fixture sent was one line of 73 characters, and it ran off the side of the
        // window instead of wrapping. No unit test could see it — a test has no
        // window, so `size_now()` is `(0, 0)` and the guard below skips the resize.
        let size = self.size_now();
        if size != (0, 0) {
            self.apply_size(size);
        } else {
            // No window yet: there is no grid to apply, and the stale one must not
            // be believed to be current.
            self.applied = Vec::new();
        }
        // The new pane is active, and it is a tab **after** Home when Home is on.
        // Going through `tab_of_session` rather than `len() - 1` is what keeps the
        // two indexes from drifting apart on the first tab that is added.
        self.note_active_tab(crate::tabs::tab_of_session(
            self.home_tab(),
            self.tabs.len() - 1,
        ));
        // A new tab is **selected for the broadcast** (the default is every tab),
        // and the strip scrolls to it — a new session off the right-hand edge would
        // look like the button did nothing.
        self.tab_opened(self.tabs.len() - 1);
        self.scroll_active_tab_into_view();
        if let Some(playback) = startup {
            self.startup_macro = Some(StartupMacro {
                pane: id,
                playback,
                until: None,
            });
        }
        // A new tab is a change of the shape: the layout file is due, for a tab
        // opened by a chord exactly as for one opened from a menu.
        self.note_layout_change();
    }

    // -----------------------------------------------------------------------
    // The sealed startup macro
    // -----------------------------------------------------------------------

    /// The **credential store** the window was handed, if it was handed one.
    ///
    /// The window owns no store of its own: the store the host panel uses is
    /// the one the caller built, and the seal's key lives in it.
    pub(super) fn credential_store(
        &self,
    ) -> Option<std::sync::Arc<dyn emuterra_secrets::SecretStore>> {
        self.host_source
            .as_ref()
            .map(|source| std::sync::Arc::clone(&source.store))
    }

    /// The **sealed startup macro** of the bookmark of that name, if it has one.
    ///
    /// The blob is read from the **bookmarks file** — the file the bookmark
    /// lives in — and it is the *sealed* blob: the steps are not in it, and
    /// this function does not try to read them.
    pub(super) fn startup_macro_blob(&self, name: &str) -> Option<String> {
        let store = self.bookmark_store()?;
        let bookmarks = store.load().ok()?;
        bookmarks
            .iter()
            .find(|b| b.name == name)
            .and_then(|b| b.startup_macro.clone())
    }

    /// Opens the bookmark's **sealed** macro — or says why it cannot be
    /// opened.
    ///
    /// ## What happens when it cannot be opened
    ///
    /// The macro **does not run**, and the **status strip says why**: a store
    /// that cannot be read (the vault is locked) and a blob that does not
    /// authenticate are two different facts, and a person who cannot tell them
    /// apart has two places to look instead of one.
    ///
    /// ## Why nothing happens when there is no macro
    ///
    /// Because most bookmarks carry no startup macro, and a strip that said
    /// "no startup macro" for every session would be a strip that is always
    /// saying something.
    pub(super) fn open_startup_macro(
        &mut self,
        name: &str,
    ) -> Option<crate::macro_playback::Playback> {
        let blob = self.startup_macro_blob(name)?;
        let Some(store) = self.credential_store() else {
            self.note = tr!("status.startup-macro-no-credentials", "name" => name);
            return None;
        };
        let macro_ = match emuterra_core::macro_seal::open(&blob, store.as_ref()) {
            Ok(m) => m,
            Err(e) => {
                self.note =
                    tr!("status.startup-macro-failed", "name" => name, "e" => &e.to_string());
                return None;
            }
        };
        let settings = crate::macro_playback::PlaybackSettings::from_settings(&self.settings);
        match crate::macro_playback::Playback::from_macro(&macro_, None, &settings) {
            Ok(playback) => Some(playback),
            Err(e) => {
                self.note =
                    tr!("status.startup-macro-failed", "name" => name, "e" => &e.to_string());
                None
            }
        }
    }
}
