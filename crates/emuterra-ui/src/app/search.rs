use super::*;

/// What the status strip says about a search — the **note**, and nothing else.
///
/// `at` is `(which match, how many)`; `None` means the search found nothing.
///
/// ## Why the cap is in the empty answer
///
/// Because "no match" on its own is a claim about the whole scrollback, and the search
/// read `cap` rows of it. A person who searches for something printed an hour ago has to
/// be able to tell "not in the last 5000 rows" from "never printed", and only one of
/// those two is what the scan can answer.
///
/// ## One function and not three strings at the call sites
///
/// Because the three answers belong together: a caller that picked between them could
/// print the wrong one for a state it did not check, and this project's recurring defect
/// is a window saying something that is only true in the case it happened to be in.
pub fn search_note(needle: &str, at: Option<(usize, usize)>, cap: usize) -> String {
    if needle.is_empty() {
        return tr!("search.idle");
    }
    // The needle as it was written **before** the sentence moved into the
    // catalogue: quoted and escaped, the way `format!` writes a string. The
    // quotes are part of the sentence the window drew, so they travel with
    // the value and the row does not add its own.
    let quoted = format!("{needle:?}");
    match at {
        // The search results' empty state is a row of
        // `empty_states::EMPTY_STATES` — its sentence and its action — and not
        // a sentence written here. The cap stays, because "no match" on its
        // own is a claim the scan cannot answer.
        //
        // The **frame** is the catalogue's and the two words it borrows from
        // the empty state are **values**: the sentence a person reads is the
        // frame, and the frame is in the window's own language.
        None => {
            let state =
                crate::empty_states::empty_state(crate::empty_states::ListId::SearchResults);
            let action = state.action.unwrap_or_default();
            // No limit set: the whole scrollback was read, and the sentence says so.
            if cap == 0 {
                return tr!(
                    "search.no-match-all",
                    "needle" => &quoted,
                    "sentence" => &state.sentence,
                    "action" => &action
                );
            }
            tr!(
                "search.no-match",
                "needle" => &quoted,
                "cap" => &cap.to_string(),
                "sentence" => &state.sentence,
                "action" => &action
            )
        }
        Some((n, m)) => tr!(
            "search.count",
            "n" => &n.to_string(),
            "m" => &m.to_string(),
            "needle" => &quoted
        ),
    }
}

/// What the status strip says while the search is **still reading**.
///
/// The count is a count of what has been found **so far**, and the strip says so: a
/// number that grew while the search ran and then stopped would be a claim about the
/// whole history that the search never made.
pub fn search_note_while_searching(needle: &str, n: usize, m: usize) -> String {
    tr!(
        "search.still-searching",
        "needle" => needle,
        "n" => &n.to_string(),
        "m" => &m.to_string(),
    )
}
impl TerminalApp {
    /// Opens the search field over the grid, or closes it.
    ///
    /// Returns whether it is open afterwards, so a caller can word its own message —
    /// the same arrangement [`Self::toggle_filter`] has.
    ///
    /// ## Opening says what the keys do
    ///
    /// Because `Ctrl+Shift+F` changes the keyboard's owner, and a person who has just
    /// lost their shell keys needs to be told which two keys give them back before they
    /// type into the wrong place.
    pub fn toggle_search(&mut self) -> bool {
        if self.search_open {
            self.close_search();
            return false;
        }
        self.search_open = true;
        self.drop_search_results();
        self.focus = Focus::Search;
        self.note = search_note("", None, self.chrome.search_max_rows);
        self.request_redraw();
        true
    }

    /// Closes the search, gives the keyboard back to the shell, and says so.
    ///
    /// ## Closing empties it
    ///
    /// The needle goes with the bar, the marks and the highlight. **One rule, three
    /// callers**: the chord, `Esc` and a click elsewhere all end here, and a rule that
    /// held the needle would mean `Esc` kept a search and a click threw it away — which
    /// is exactly the sort of difference nobody can predict. Opening is then a *fresh*
    /// search every time, which is what `Ctrl+Shift+F` means everywhere else.
    pub fn close_search(&mut self) {
        self.close_search_state();
        if self.focus == Focus::Search {
            self.focus = Focus::Terminal;
        }
        self.note = tr!("status.search-closed");
        self.request_redraw();
    }

    /// Whether the search bar's **`.*`** switch is on (`ui.search_regex`).
    pub fn search_regex_enabled(&self) -> bool {
        self.chrome.search_regex
    }

    /// Whether the search bar's **`Aa`** switch is on (`ui.search_case_sensitive`).
    pub fn search_case_sensitive_enabled(&self) -> bool {
        self.chrome.search_case_sensitive
    }

    /// Turns the search bar's **regular-expression** switch over and runs the search
    /// again.
    ///
    /// The switch is drawn, so it is a **control**: a click must change it, or a
    /// person could see which mode the search was in and
    /// not change it. The change is the **running window's** —
    /// `ui.search_regex` is the saved default a new window reads, and a click does
    /// not write a settings file. The status strip says so.
    pub fn toggle_search_regex(&mut self) -> bool {
        self.chrome.search_regex = !self.chrome.search_regex;
        self.search_switch_changed(
            &tr!("status.search-regex-label"),
            self.chrome.search_regex,
            "ui.search_regex",
        );
        self.chrome.search_regex
    }

    /// Turns the search bar's **case-sensitive** switch over and runs the search
    /// again, for the reason [`Self::toggle_search_regex`] gives.
    pub fn toggle_search_case(&mut self) -> bool {
        self.chrome.search_case_sensitive = !self.chrome.search_case_sensitive;
        self.search_switch_changed(
            &tr!("status.search-case-label"),
            self.chrome.search_case_sensitive,
            "ui.search_case_sensitive",
        );
        self.chrome.search_case_sensitive
    }

    /// One switch changed: say so, and search again when there is a needle.
    ///
    /// The results are **dropped** before the new search: they are the answers to
    /// the **other** mode's question, and keeping them would paint matches the new
    /// pattern does not have for as long as the search takes to find the first
    /// block.
    pub(super) fn search_switch_changed(&mut self, what: &str, on: bool, key: &str) {
        let mut note = if on {
            tr!("status.search-on", "what" => what, "key" => key)
        } else {
            tr!("status.search-off", "what" => what, "key" => key)
        };
        if self.search_open && !self.search.value().is_empty() {
            self.drop_search_results();
            self.start_search();
            note.push_str(" — ");
            note.push_str(&self.note);
        }
        self.note = note;
        self.request_redraw();
    }

    /// The search is **off**: the bar, the needle, the marks and the marker all go.
    ///
    /// Separate from [`Self::close_search`] because two callers want this without the
    /// note and without the keyboard rule — a click on the quick-connect row, which is
    /// taking the keyboard itself.
    pub(super) fn close_search_state(&mut self) {
        self.search_open = false;
        self.search.clear();
        self.drop_search_results();
    }

    /// Throws the matches away without closing the field.
    ///
    /// The one thing that does **not** say anything: it is what a new search, an edit of
    /// the needle and a clear of the scrollback all want, and a note would be overwritten
    /// by the caller's own in two of the three.
    pub(super) fn drop_search_results(&mut self) {
        self.search_matches.clear();
        self.search_at = None;
        self.searcher = None;
        self.search_rows_read = 0;
        self.search_pruned_at = 0;
    }

    /// Finds the next match: scans, moves the view to it and marks it. Whether one was
    /// found.
    ///
    /// ## The three outcomes, and all three say something
    ///
    /// No session on this tab, no needle, and no match are three different situations
    /// and each gets its own sentence — a person who pressed `Enter` on the Home tab
    /// and read "no match" would conclude their scrollback was empty.
    ///
    /// ## `Enter` again advances, and wraps
    ///
    /// [`Self::search_at`] carries the **needle** with the position, so a second
    /// `Enter` on an unedited field is "the next one" and a second `Enter` on an edited
    /// one is "search again from the newest".
    ///
    /// ## The search is the **engine**, and it reads in slices
    ///
    /// The engine is `emuterra_termcore`'s: one step reads at most `ui.search_block_rows`
    /// rows, so a history of a hundred thousand lines is read over a hundred frames and
    /// the window never freezes. The **first** step happens here — a person who pressed
    /// `Enter` wants an answer now — and the rest happen one per frame in
    /// [`Self::tick_search`].
    pub fn run_search(&mut self) -> bool {
        let needle = self.search.value().to_string();
        let same = self
            .search_at
            .as_ref()
            .map(|(seen, _)| *seen == needle)
            .unwrap_or(false);
        if same {
            // The needle is the same: this is "the next one", and `Enter` is the
            // **older** direction.
            return self.advance_search(true);
        }
        self.start_search()
    }

    /// Starts a search: compiles the pattern and reads the first block.
    ///
    /// Whether a match was found.
    ///
    /// ## A pattern that does not compile searches **nothing**
    ///
    /// The message is the `regex` crate's own — "regex parse error: …" — because a
    /// person who typed a broken pattern wants to know what is wrong with it. And
    /// nothing is searched: a pattern that does not compile is not a literal, and
    /// searching it as one would answer a question nobody asked.
    pub(super) fn start_search(&mut self) -> bool {
        let needle = self.search.value().to_string();
        let cap = self.chrome.search_max_rows;
        // `0` is "the whole scrollback" (`ui.search_max_rows`).
        let reads = if cap == 0 { usize::MAX } else { cap };
        if self.active_pane().is_none() {
            // The matches are **dropped** and not merely kept: they are places in a
            // session's text, and the Home tab has no text — leaving a marker drawn from
            // one would put an accent bar on a row of the start page.
            self.drop_search_results();
            self.note = tr!("status.search-no-session");
            return false;
        }
        if needle.is_empty() {
            // The old answers are dropped: they are the answers to **another**
            // question, and a needle that was emptied asks a new one.
            self.drop_search_results();
            self.note = search_note(&needle, None, cap);
            return false;
        }
        let query = emuterra_termcore::SearchQuery {
            pattern: needle.clone(),
            regex: self.chrome.search_regex,
            case_sensitive: self.chrome.search_case_sensitive,
        };
        let compiled = match query.compile() {
            Ok(compiled) => compiled,
            Err(reason) => {
                self.drop_search_results();
                self.note = reason.to_string();
                self.request_redraw();
                return false;
            }
        };
        let (searcher, oldest) = {
            let grid = self
                .active_pane()
                .expect("the pane was there a line ago")
                .session
                .terminal()
                .grid();
            (
                emuterra_termcore::search::Searcher::new(grid, compiled, reads),
                grid.first_line_id().0,
            )
        };
        self.searcher = Some(searcher);
        self.search_matches.clear();
        self.search_at = None;
        self.search_pruned_at = oldest;
        // The first block: an answer now, and the rest of the history over the frames
        // that follow.
        self.step_search();
        if self.search_matches.is_empty() {
            // The view is left **alone**, and so is the marker: a search that found
            // nothing has nothing to point at, and moving the view to prove it would be
            // a scrollback search that scrolls for no reason.
            self.search_at = None;
            self.note = self.search_note_now(&needle);
            self.request_redraw();
            return false;
        }
        self.search_at = Some((needle, 0));
        let note = self.search_note_now(self.search.value());
        self.note = note;
        self.scroll_to_match();
        // The copy mode's **cursor** goes to the first match, the same way it
        // goes to every other one.
        self.copy_mode_cursor_to_match();
        self.request_redraw();
        true
    }

    /// Moves to the next match: **older** or **newer**, wrapping.
    ///
    /// ## Older is `+ 1`, because the list is newest-first
    ///
    /// The engine walks the text newest first, so the list is newest-first too, and
    /// the **older** match is the one after the current one.
    ///
    /// ## A search that is still running is **read further**
    ///
    /// The matches that are not found yet are the older ones, so a person who pressed
    /// `Enter` on a hundred-thousand-line history would be told "no match" while the
    /// engine was still reading. One more block is read here, so there is something to
    /// move to.
    pub fn advance_search(&mut self, older: bool) -> bool {
        if self.search_at.is_none() {
            return self.start_search();
        }
        if self.searcher.is_some() {
            self.step_search();
        }
        let total = self.search_matches.len();
        if total == 0 {
            return false;
        }
        let current = self.search_at.as_ref().map(|(_, i)| *i).unwrap_or(0);
        let at = if older {
            (current + 1) % total
        } else {
            (current + total - 1) % total
        };
        self.search_at = Some((self.search.value().to_string(), at));
        let note = self.search_note_now(self.search.value());
        self.note = note;
        self.scroll_to_match();
        // The copy mode's **cursor** goes to the match the view is on, so
        // the mode and the view cannot disagree about which match is the
        // current one.
        self.copy_mode_cursor_to_match();
        self.request_redraw();
        true
    }

    /// Reads **one block** of the search and keeps the matches it found.
    ///
    /// The engine is **taken out** of the window for the length of the step, because
    /// the step needs the grid and the grid belongs to the window: a borrow of one
    /// through a field of the other is a borrow of all of it.
    pub(super) fn step_search(&mut self) {
        let Some(mut searcher) = self.searcher.take() else {
            return;
        };
        let block = self.chrome.search_block_rows.max(1);
        let (progress, found) = {
            let Some(pane) = self.active_pane() else {
                return;
            };
            let grid = pane.session.terminal().grid();
            let had = self.search_matches.len();
            let progress = searcher.step(grid, block);
            let all = searcher.matches();
            let found = all[had.min(all.len())..].to_vec();
            (progress, found)
        };
        self.search_matches.extend(found);
        self.search_rows_read = progress.rows_read;
        if !progress.done {
            self.searcher = Some(searcher);
        }
        // The count grows while the search runs, and the status strip says so.
        // Also when **nothing has matched yet** (`search_at` is `None`): the strip said
        // "still searching" for the first block and, without this, kept saying it after
        // the search was over, a spinner that never ended.
        let needle = self
            .search_at
            .as_ref()
            .map(|(needle, _)| needle.clone())
            .unwrap_or_else(|| self.search.value().to_string());
        self.note = self.search_note_now(&needle);
        self.request_redraw();
    }

    /// **One block of the search per frame**.
    ///
    /// The search reads the history in slices, and the slice is one frame: the
    /// window's frame budget is 16 ms and a step of a thousand rows fits in it. The
    /// search therefore **grows** over the frames instead of freezing the window for
    /// the length of the history.
    ///
    /// The matches whose line is gone are **dropped** here, and not on every frame:
    /// a line can only go away when the history is trimmed or cleared, and both move
    /// the oldest line's id, so the check is made when that id moves.
    pub fn tick_search(&mut self) {
        self.prune_dead_matches();
        if self.searcher.is_none() {
            return;
        }
        self.step_search();
        // The first block found nothing, so there was no position; a
        // later block did. The view goes to that first match now — without this the
        // strip kept saying "no match" for a line that was found.
        if self.search_at.is_none() && !self.search_matches.is_empty() {
            self.search_at = Some((self.search.value().to_string(), 0));
            self.note = self.search_note_now(self.search.value());
            self.scroll_to_match();
            self.copy_mode_cursor_to_match();
        }
    }
}
impl TerminalApp {
    /// How many rows of the grid the search strip lies over.
    ///
    /// **The rows the view must keep clear**, because the strip is drawn over the
    /// grid's own top: a match scrolled to row `0` is a match under the plate that
    /// found it. `0` when the strip is closed or has no room — and then the view
    /// keeps the old rule, because nothing is covering anything.
    ///
    /// The arithmetic is the chrome's own ([`chrome::search_covered_rows`]), from
    /// the same band the painter paints and the hit map presses.
    pub(super) fn search_covered_rows(&self) -> usize {
        if !self.search_open {
            return 0;
        }
        let l = self.layout_for(self.size_now());
        let m = self.measurer();
        let count = chrome::search_bar_text(self.search_position(), self.chrome.search_max_rows);
        let bar = chrome::search_bar(&l, &self.chrome, &m, self.search.value(), count.as_deref());
        chrome::search_covered_rows(bar, l.terminal, self.metrics.cell_height).min(self.grid_rows())
    }

    /// What the status strip says about the search **now**.
    ///
    /// The count of a search that is still running is a count of what has been found
    /// **so far**, and the strip says so — a count that grew while the search ran and
    /// then stopped at a number would be a claim about the whole history that the
    /// search never made.
    pub(super) fn search_note_now(&self, needle: &str) -> String {
        let cap = self.chrome.search_max_rows;
        match self.search_at.as_ref() {
            Some((_, at)) => {
                let n = at + 1;
                let m = self.search_matches.len();
                if self.searcher.is_some() {
                    search_note_while_searching(needle, n, m)
                } else {
                    search_note(needle, Some((n, m)), cap)
                }
            }
            None => {
                if self.searcher.is_some() {
                    search_note_while_searching(needle, 0, self.search_matches.len())
                } else {
                    search_note(needle, None, cap)
                }
            }
        }
    }
}
impl TerminalApp {
    /// Applies one key to the search field, and reports whether the field used it.
    ///
    /// `true` means the key was **the field's**, so the caller must not also send it to
    /// the shell — for the reason [`Self::quick_press`] gives, and here it is worse: a
    /// search that typed `rm -rf` into the shell while the person typed it into the
    /// field is not a mistake anybody makes once.
    pub fn search_press(&mut self, k: Key) -> bool {
        if self.focus != Focus::Search {
            return false;
        }
        // The field's **own chords** first: `Ctrl+A`, `Ctrl+C`, `Ctrl+V` and
        // `Ctrl+X` belong to the field that has the keyboard, not to the shell
        // behind it.
        if let Some(chord) = field_chord(k) {
            let outcome = apply_field_chord(&mut self.search, chord, self.clipboard.as_mut());
            if let Some(note) = outcome.note {
                self.note = note;
            }
            // **Every** route that changes the needle drops the old answers —
            // the typed ones, the deleted ones and the clipboard's (a paste is
            // an edit like any other). The matches are the answers to *one*
            // question, and an edited needle asks another.
            if outcome.changed {
                self.drop_search_results();
            }
            self.request_redraw();
            return true;
        }
        // `Backspace` and `Delete` are the same effect and only this function knows
        // which side of the caret the key means — `field.rs`'s own doc says so.
        let backspace = matches!(k.code, KeyCode::Backspace | KeyCode::Delete) && !k.ctrl && !k.alt;
        match search_key(k) {
            crate::field::FieldEffect::Insert(c) => {
                self.search.insert(c);
                // **Typing invalidates the old answers**, and only here: a `MARK-003` that
                // has become `MARK-004` must not leave a marker on the row the first one
                // was on, and the marker is drawn from a row index. Below `Submit` it
                // would be wrong — that arm's answers are the ones being asked for.
                self.drop_search_results();
            }
            crate::field::FieldEffect::Delete => {
                if backspace {
                    self.search.backspace();
                } else {
                    self.search.delete();
                }
                self.drop_search_results();
            }
            // A caret that moves does not change the needle, so the answers stand: `Left`
            // inside a matched row must not throw away the match the person is reading.
            crate::field::FieldEffect::Move(n) => {
                if n < 0 {
                    self.search.left();
                } else {
                    self.search.right();
                }
            }
            crate::field::FieldEffect::MoveSelect(n) => {
                if n < 0 {
                    self.search.select_left();
                } else {
                    self.search.select_right();
                }
            }
            crate::field::FieldEffect::Home => self.search.home(),
            crate::field::FieldEffect::End => self.search.end(),
            crate::field::FieldEffect::SelectHome => self.search.select_home(),
            crate::field::FieldEffect::SelectEnd => self.search.select_end(),
            crate::field::FieldEffect::SelectAll => self.search.select_all(),
            // The clipboard effects are answered by `field_chord` above; the
            // arms keep the match total.
            crate::field::FieldEffect::Edit(_)
            | crate::field::FieldEffect::Copy
            | crate::field::FieldEffect::Paste
            | crate::field::FieldEffect::Cut => {}
            crate::field::FieldEffect::Submit => {
                // `Enter` is the **older** match and `Shift+Enter` the **newer**
                // one, and both wrap.
                if k.shift {
                    self.advance_search(false);
                } else {
                    self.run_search();
                }
            }
            crate::field::FieldEffect::Cancel => self.close_search(),
            crate::field::FieldEffect::None => return false,
        }
        self.request_redraw();
        true
    }

    /// Whether the search field is open.
    pub fn search_is_open(&self) -> bool {
        self.search_open
    }

    /// The search field, for the window's own key handling and for a test.
    pub fn search_field(&self) -> &crate::field::Field {
        &self.search
    }

    /// The mutable half, for the same reason [`Self::filter_field_mut`] has one: a field
    /// is typed into one character at a time and a test needs to set it whole.
    pub fn search_field_mut(&mut self) -> &mut crate::field::Field {
        &mut self.search
    }

    /// How many rows the search has read.
    ///
    /// The **instrument**: a bound that cannot be counted is a claim, and this is how
    /// a test sees that one frame of the search reads a block and not the whole
    /// history.
    pub fn search_rows_read(&self) -> usize {
        self.search_rows_read
    }

    /// The matches the last search found, **newest first**.
    ///
    /// A **place** and not an index: the places name their lines by the stable id, so
    /// a match stays on its text while the history is trimmed.
    pub fn search_matches(&self) -> &[emuterra_termcore::search::Match] {
        &self.search_matches
    }

    /// Which match the view is on, as `(n, m)`, or `None` before the first search.
    pub fn search_position(&self) -> Option<(usize, usize)> {
        let (_, at) = self.search_at.as_ref()?;
        Some((at + 1, self.search_matches.len()))
    }

    /// The **place** the current match is at, or `None`.
    ///
    /// The **place and not the row**, because the place names its line by the stable
    /// id and survives the history being trimmed; `viewport_row_of` turns it into a
    /// position on screen, and doing that here would mean the marker slid down the
    /// screen as lines were printed.
    pub fn search_current(&self) -> Option<emuterra_termcore::search::Match> {
        let (_, at) = self.search_at.as_ref()?;
        self.search_matches.get(*at).copied()
    }
}
impl TerminalApp {
    /// Where each match sits on the scrollback track, for the painter.
    ///
    /// Borrowed rather than stored: it is derived from the grid's **current** history and
    /// viewport every frame, and a stored copy would be a set of positions the terminal
    /// had already invalidated by the time the bar drew them.
    pub(super) fn search_marks(&self) -> Vec<chrome::SearchTick> {
        let history = self.active_scrollback_len();
        let rows = self.grid_rows();
        let viewport_top = self.viewport_top();
        let current = self.search_current();
        self.search_matches
            .iter()
            .filter_map(|m| {
                let index = self.match_index(Some(*m))?;
                let row = viewport_row_of(index, history, viewport_top)?;
                Some(chrome::SearchTick {
                    // The **row**, not the index: the track is a window onto the rows
                    // that are on screen, so a mark's place is `row / rows` and an
                    // index would put the marks of a 50 000-line history in the wrong
                    // place as soon as the view moved.
                    frac: row as f32 / rows as f32,
                    current: current == Some(*m),
                })
            })
            .collect()
    }
}
impl TerminalApp {
    /// The search state a capture needs: a needle with several matches, and the
    /// **second** one current, so the picture shows both colours.
    // developer's own: capture fixture
    pub(super) fn demo_search(&mut self) -> bool {
        if !self.search_open {
            self.toggle_search();
        }
        self.search_field_mut().set_text("web-1");
        if !self.run_search() {
            return false;
        }
        // The second match is the current one: the first and the third are drawn in
        // `terminal.search_match`, the second in `terminal.search_current`.
        self.advance_search(true);
        true
    }
}
