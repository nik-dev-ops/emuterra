use super::*;

/// The window width below which the sidebar collapses **by itself**.
///
/// The forms-and-dialogs design's **working width**. *"At ≥ 1169×635 no popup
/// scrolls"*. Below it the window is "small" by the same standard the dialogs use, so
/// the hosts sidebar gives the terminal its room, since a
/// person with a small window collapses the sidebar anyway.
///
/// ## Why this number and not "80 columns at the current font"
///
/// It is **font- and sidebar-width- independent**, so a font zoom or a sidebar drag
/// does not move the collapse point — a threshold computed from the cell width and the
/// current sidebar would. At the default font and sidebar it leaves the terminal
/// comfortably wider than 80 columns when it fires, so it errs on the side of giving
/// the terminal room, which is the point.
///
/// A **constant, not a setting**: the switch is `ui.sidebar_auto_collapse`, and this is
/// the design's number. It is compared against the window's width in the interface's
/// own units (the physical width divided by the chrome's scale), the units
/// `ui.sidebar_width` is stored in.
///
/// Distinct from [`crate::chrome::SIDEBAR_AUTO_COLLAPSE`] (480 px), the layout's
/// pure-geometry floor for a window too narrow to hold the grid at all; this one is the
/// app's stateful rule, higher up, that remembers and restores the width.
pub const SIDEBAR_AUTO_COLLAPSE_WIDTH: f32 = 1169.0;

/// The rows of the sidebar that survive a filter.
///
/// ## The rules, and where they live
///
/// The **rules** are in [`crate::sidebar_filter`]: a folder survives only when
/// something under it survived, a folder that matches is kept whole, and the
/// rows inside a folder are ordered by their score. The **query language** — the
/// terms, the four prefixes and the scoring — is in
/// [`emuterra_session::filter`], because `emt hosts --filter` has to be the
/// same rule and the CLI may not depend on this crate.
///
/// This function is the **window's** door into them, and it takes the facts
/// because a query may ask about the resolved user, group, port and host name
/// and not only about the alias.
///
/// ## The two rules, and why they are rules rather than conveniences
///
/// **A folder survives only when something under it survived.** A group whose
/// every child was filtered out is a row that leads nowhere, and a person who
/// clicks it finds an empty panel and concludes the filter is broken. The first
/// version kept every folder and the sidebar filled with empty groups the moment
/// anybody typed.
///
/// **A folder that matches is kept whole.** Typing `PROD` is a request to see
/// production, not to see the one host in it called `PROD`. So a folder row is
/// matched on its own label *and* passed through as a container, and only its
/// non-matching children are dropped.
///
/// An empty needle returns the rows **unchanged**, so "I typed nothing" cannot
/// re-flow the tree.
pub fn filter_rows(
    rows: &[TreeRow],
    facts: &[emuterra_session::filter::HostFacts],
    needle: &str,
    mode: emuterra_session::filter::FilterMode,
) -> Vec<TreeRow> {
    crate::sidebar_filter::filter_rows(rows, facts, needle, mode)
}

/// Which **row of the viewport** shows `index`, or `None` when it shows nothing.
///
/// `index` is an index into [`searchable_rows`] — `history` is how many of those are the
/// scrollback's and the rest are the screen's — and `viewport_top` is the grid's own
/// offset from the live bottom.
///
/// ## The arithmetic, and why it is the same arithmetic twice
///
/// The viewport shows the content from `history - viewport_top` onwards, so row `r` of the
/// screen is content `history - viewport_top + r`. Both the scroll-to and the
/// highlight-drawing ask this question, and two copies of it would be how a search ends
/// up highlighting one line and showing another.
///
/// ## Why the answer is `Option`
///
/// Because a match **off screen is a real state**: the reader has scrolled away from it,
/// and a function that returned a row anyway would have the painter draw a marker outside
/// the band (`layout`'s `clip` is the second line of defence, not the first).
pub fn viewport_row_of(index: usize, history: usize, viewport_top: usize) -> Option<usize> {
    let first = history.saturating_sub(viewport_top);
    index.checked_sub(first)
}

/// The key the **session tree** acts on while a row is selected.
///
/// Its own enum and not [`QuickKey`], and the reason is that the two answer different
/// questions: the quick-connect row asks "is this character text?", and the tree asks
/// "is this one of my four keys?". `QuickKey` has no `Up` and no `Down` — those are
/// shell keys — so extending it would have meant adding two variants the field has no
/// answer for, which is how a `Pass` arm becomes a lie.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeKey {
    /// `ArrowUp`: the previous row.
    Up,
    /// `ArrowDown`: the next row.
    Down,
    /// `Enter`: open the row, or collapse the folder.
    Enter,
    /// `Escape`: give the selection up.
    Escape,
    /// Not the tree's — the key belongs to the shell.
    Pass,
}

/// The background overrides for a selection, one per covered row.
///
/// The selection is **two places and a mode**, so the rows it covers are
/// asked of the **model**
/// ([`emuterra_termcore::selection::Selection::spans_for_row`]) and not
/// worked out here: a window that computed the rows itself would be a second
/// answer to "which cells are selected", and the copy and the paint would
/// then be able to disagree.
///
/// The rows are the **visible** ones — the viewport's — because a row that is
/// not on the screen cannot be painted.
///
/// The colour is the caller's: `terminal.selection_color`, read out of the
/// schema by whoever built the window.
pub fn selection_highlights(
    grid: &emuterra_termcore::Grid,
    selection: &emuterra_termcore::selection::Selection,
    colour: [f32; 4],
) -> Vec<emuterra_termgpu::pipeline::CellHighlight> {
    let cols = grid.cols();
    let mut out = Vec::new();
    for row in 0..grid.rows() {
        let id = TerminalApp::viewport_line_id(grid, row);
        let Some((start, end)) = selection.spans_for_row(id, cols) else {
            continue;
        };
        if end <= start {
            continue;
        }
        out.push(emuterra_termgpu::pipeline::CellHighlight::background(
            row, start, end, colour,
        ));
    }
    out
}

/// The selection's overrides, cut to a pane's **clipped** snapshot.
///
/// A split pane's drawing holds only the cells inside its band (see
/// [`PaneDrawing`]); the selection is still asked of the full grid, because the
/// model knows the text a person selected and not the rectangle it is drawn in.
/// This is the one conversion: a row past the last kept row cannot be painted,
/// and a run that starts or ends past the last kept column is shortened to the
/// columns that exist. The renderer applies an override only to the cells it
/// walks, so this is belt and braces — but it is the *explicit* bound, and a
/// test can ask about it rather than infer it from the draw loop.
pub fn clip_highlights(
    highlights: &[emuterra_termgpu::pipeline::CellHighlight],
    cols: u16,
    rows: u16,
) -> Vec<emuterra_termgpu::pipeline::CellHighlight> {
    highlights
        .iter()
        .filter_map(|highlight| {
            if highlight.row >= rows || highlight.start >= cols {
                return None;
            }
            let end = highlight.end.min(cols);
            (end > highlight.start)
                .then_some(emuterra_termgpu::pipeline::CellHighlight { end, ..*highlight })
        })
        .collect()
}

/// The column range a match covers **on one row**, `end` exclusive.
///
/// `None` when the row is not part of the match.
///
/// ## A match that crosses a wrap covers **two** rows
///
/// The match's two ends are two places, and a match that straddles a wrap begins on
/// one row and ends on the next: the first row is covered from the match's column to
/// the end of the row, and the last one from its first column to the match's end. The
/// row's own width is the caller's, because the **history's** rows keep the width
/// they were printed at and the screen's rows the width of the window.
pub fn match_span(
    m: emuterra_termcore::search::Match,
    id: emuterra_termcore::LineId,
    cols: u16,
) -> Option<(u16, u16)> {
    if m.start.line == id && m.end.line == id {
        return Some((m.start.col, m.end.col));
    }
    if m.start.line == id {
        return Some((m.start.col, cols));
    }
    if m.end.line == id {
        return Some((0, m.end.col));
    }
    None
}

/// The last place in a grid's text that carries something.
///
/// **The whole text** — the history first and the screen after it — because
/// "everything" means everything, and the rows below the cursor are blank
/// and a selection that reached them would copy a screenful of empty
/// lines.
pub(super) fn last_content_point(
    grid: &emuterra_termcore::Grid,
) -> Option<emuterra_termcore::selection::Point> {
    let total = grid.scrollback_len() + grid.rows() as usize;
    for index in (0..total).rev() {
        let id = grid.line_id_of(index);
        let Some(line) = grid.line(id) else {
            continue;
        };
        for (col, cell) in line.cells().iter().enumerate().rev() {
            if !cell.is_blank() {
                return Some(emuterra_termcore::selection::Point::new(id, col as u16));
            }
        }
    }
    None
}

/// The place of the **cursor** in the grid's text.
///
/// The cursor is on the screen, and the screen's rows continue the history's
/// numbering — so the cursor's line is the history's length plus its row.
pub(super) fn cursor_point(
    grid: &emuterra_termcore::Grid,
) -> Option<emuterra_termcore::selection::Point> {
    let cursor = grid.cursor();
    let index = grid.scrollback_len() + cursor.row as usize;
    Some(emuterra_termcore::selection::Point::new(
        grid.line_id_of(index),
        cursor.col,
    ))
}

/// What one keypress means to the selected tree row.
///
/// Returned rather than handled at the call site, for the reason [`quick_key`] exists:
/// the rule is one function with tests on it rather than a `match` in an event handler
/// nobody can reach.
pub fn tree_key_of(k: Key) -> TreeKey {
    match k {
        Key {
            code: KeyCode::Up,
            ctrl: false,
            alt: false,
            ..
        } => TreeKey::Up,
        Key {
            code: KeyCode::Down,
            ctrl: false,
            alt: false,
            ..
        } => TreeKey::Down,
        Key {
            code: KeyCode::Enter,
            ctrl: false,
            alt: false,
            ..
        } => TreeKey::Enter,
        Key {
            code: KeyCode::Escape,
            ctrl: false,
            alt: false,
            ..
        } => TreeKey::Escape,
        // Everything else, and **`Ctrl` counts**: `Ctrl+Up`/`Ctrl+Down` walk the shell's
        // history by a word and `Ctrl+Enter` is `readline`'s own, so a tree that took
        // them would break history for every person who clicked a row. `Shift` does not
        // count, for the reason `quick_key`'s `Char` arm gives.
        _ => TreeKey::Pass,
    }
}

/// Whether `hit` is one of the **Settings page's own targets**, and therefore a click
/// that gives the page the keyboard.
///
/// ## Why this is one list and not a line in each click arm
///
/// Because *"a click inside the page gives it the keyboard"* is **one** rule, and a
/// rule written into nine arms is nine places that can forget it — the tenth arm
/// added later would be the one that did. The arms that follow this test answer the
/// **other** question (where inside the page the keyboard is, `PageFocus`); this one
/// answers whether the page has it at all, which is what [`TerminalApp::press`] gates
/// on and what the painter's focus ring shows.
///
/// A page target can only be in the frame's map while the page is the tab showing
/// (`ChromeState::settings_page` is `Some` only then), so this cannot hand the
/// keyboard to a page that is not on screen.
pub fn hit_takes_the_page_keyboard(hit: chrome::Hit) -> bool {
    matches!(
        hit,
        chrome::Hit::PageCategory(_)
            | chrome::Hit::PageRow(_)
            | chrome::Hit::PageControl(_)
            | chrome::Hit::PageReset(_)
            | chrome::Hit::PageSearch
            | chrome::Hit::PageSearchClear
            | chrome::Hit::PageKeybindings
            | chrome::Hit::PageHit(_)
            | chrome::Hit::PageScroll
            | chrome::Hit::PageScrollUp
            | chrome::Hit::PageScrollDown
            | chrome::Hit::PageScrollThumb
            | chrome::Hit::SettingsButton(_)
    )
}

/// What one key does to the selection, given the rows that are on screen.
///
/// ## Total, and **clamped** at both ends
///
/// Every variant of [`TreeKey`] has an arm and every answer is a [`TreeKeyEffect`], so
/// "what does this key do" cannot be answered differently by two callers. Neither end
/// **wraps**: a tree that jumps from the last row to the first is a tree where `Down`
/// appears broken, and the selection is on a row the person cannot see coming.
///
/// ## `Enter` reads the row's **kind**
///
/// A folder toggles and a host opens, because those are different acts and a flag
/// somewhere saying which one this row is would be a second copy of
/// [`chrome::RowKind`]. A local-shell row is neither — it is not a folder, so it must
/// not be collapsed — and it opens, which is why the test asserts it separately.
///
/// ## `Escape` is the tree's only way out
///
/// [`TreeKeyEffect::Deselect`], and **not** `None`: without it there is no way to give
/// the selection up without the mouse, and while a row is selected `Enter` opens it. A
/// person who clicked a row and then wanted a newline in their shell would have no key
/// to press.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeKeyEffect {
    /// Move the selection to this row.
    Select(usize),
    /// Open this row: a **host** gets a connection, as a double click does.
    Open(usize),
    /// Collapse or expand this row's **folder**.
    Toggle(usize),
    /// Give the selection up and hand the keyboard back to the shell.
    Deselect,
    /// Nothing happened; the key is the shell's.
    None,
}

/// What one key does to the selection.
///
/// `rows` is the **visible** tree, and the index is an index into it — the same index
/// [`chrome::Hit::TreeRow`] carries and the same one [`chrome::ChromeState::selected_row`]
/// holds, so the keyboard and the mouse move one thing rather than two.
///
/// A `selected` that points past the end (a filter removed the rows) is treated as
/// `None`, which is what makes a window recover from a filter instead of selecting a
/// row that is not on screen.
pub fn tree_key(selected: Option<usize>, rows: &[TreeRow], key: TreeKey) -> TreeKeyEffect {
    if rows.is_empty() {
        return TreeKeyEffect::None;
    }
    let at = selected.filter(|&i| i < rows.len());
    match key {
        TreeKey::Up => TreeKeyEffect::Select(match at {
            Some(i) => i.saturating_sub(1),
            // `Up` with nothing selected goes to the **top**: it is the key that moves
            // backwards, and "backwards from nowhere" is the beginning of the list.
            None => 0,
        }),
        TreeKey::Down => TreeKeyEffect::Select(match at {
            Some(i) => (i + 1).min(rows.len() - 1),
            None => 0,
        }),
        TreeKey::Enter => match at {
            Some(i) if matches!(rows[i].kind, chrome::RowKind::Folder { .. }) => {
                TreeKeyEffect::Toggle(i)
            }
            Some(i) => TreeKeyEffect::Open(i),
            None => TreeKeyEffect::None,
        },
        TreeKey::Escape => TreeKeyEffect::Deselect,
        TreeKey::Pass => TreeKeyEffect::None,
    }
}

/// The region `Ctrl+F6` (`forward`) or `Ctrl+Shift+F6` (`!forward`) moves to.
///
/// **Terminal → Tree → Tabs (with its `+`) → Side tabs → Status → Terminal**, and the reverse the other way. Any focus
/// that is not one of the three regions — a field, a search, a panel — starts the
/// walk at the terminal, because the regions are places in the window and a
/// field is on top of one: the first press has to say which place, and "the one
/// the fields are over" is the terminal.
pub fn focus_region_next(focus: Focus, forward: bool) -> Focus {
    match (focus, forward) {
        (Focus::Tree, true) => Focus::Tabs,
        (Focus::Tree, false) => Focus::Terminal,
        (Focus::Tabs, true) => Focus::SideTabs,
        (Focus::Tabs, false) => Focus::Tree,
        (Focus::SideTabs, true) => Focus::Status,
        (Focus::SideTabs, false) => Focus::Tabs,
        (Focus::Status, true) => Focus::Terminal,
        (Focus::Status, false) => Focus::SideTabs,
        // `Terminal`, and every focus that is not a region.
        (_, true) => Focus::Tree,
        (_, false) => Focus::Status,
    }
}
/// What the sidebar's **filter box** shows.
///
/// The field remains visible above the Sessions tree. `open` controls whether
/// the field owns the keyboard; it does not control visibility.
///
/// ## Why a **free function** and not a method
///
/// Because a method taking `&self` ties its answer to **all** of `self`, and
/// `frame_parts` holds that borrow inside the [`chrome::ChromeState`] it is
/// building while the painter needs `&mut self.window`. A function taking the
/// **field** borrows only the field the answer comes from — the same rule
/// [`quick_connect_view`] follows.
pub fn sidebar_filter_view(
    filter: &crate::field::Field,
    _open: bool,
    focused: bool,
) -> Option<chrome::SidebarFilter<'_>> {
    Some(chrome::SidebarFilter {
        text: filter.value(),
        caret: filter.display_caret(),
        focused,
    })
}

impl TerminalApp {
    /// Open the sidebar filter, or close it and put the tree back.
    ///
    /// Closing **restores the unfiltered tree** rather than leaving it filtered
    /// with no visible way to clear it: the way out of a filter a person cannot
    /// see is a filter they do not know they are in.
    ///
    /// ## The filter takes the **keyboard**
    ///
    /// Because it is a **field**: the box is drawn at the top of the sidebar
    /// with the text and a caret in it, and a field that has a caret and does
    /// not have the keyboard is a field a person cannot type into. The
    /// keyboard goes back to the terminal when the filter closes.
    pub fn toggle_filter(&mut self) -> bool {
        self.filter_open = !self.filter_open;
        self.note = if self.filter_open {
            // **Saying so is the point.** `clicking_any_button_changes_something_or_
            // says_why_not` caught this: opening the filter changed the sidebar
            // and said nothing in the note, so from the test's side — and from
            // anybody watching the status strip — the button did nothing.
            tr!("status.filter-open")
        } else {
            self.filter.clear();
            self.filtered_rows = None;
            self.search_view = crate::sidebar_filter::SearchView::default();
            self.tree = self.visible_tree();
            self.mark_open_rows();
            self.tree_scroll = 0.0;
            tr!("status.filter-cleared")
        };
        if self.filter_open {
            self.focus = Focus::Filter;
        } else if self.focus == Focus::Filter {
            self.focus = Focus::Terminal;
        }
        self.filter_open
    }

    /// The filter's own view — for a test and for the window's own use.
    pub fn filter_view(&self) -> Option<chrome::SidebarFilter<'_>> {
        sidebar_filter_view(&self.filter, self.filter_open, self.focus == Focus::Filter)
    }

    /// Applies one key to the filter's field, and reports whether the field
    /// used it.
    ///
    /// The **same** rules the scrollback search's field keeps: a field that
    /// has the keyboard owns **every** key, so a letter typed into the filter
    /// never reaches the shell behind it.
    pub fn filter_press(&mut self, k: emuterra_termcore::Key) -> bool {
        if self.focus != Focus::Filter {
            return false;
        }
        use emuterra_termcore::KeyCode;
        // The field's **own chords** first — `Ctrl+A`, `Ctrl+C`, `Ctrl+V` and
        // `Ctrl+X` belong to the field that has the keyboard.
        if let Some(chord) = crate::app::field_chord(k) {
            let outcome =
                crate::app::apply_field_chord(&mut self.filter, chord, self.clipboard.as_mut());
            if let Some(note) = outcome.note {
                self.note = note;
            }
            // A paste, a cut or an undo is an edit like a typed letter: the list
            // follows the new text.
            if outcome.changed {
                self.apply_filter();
            }
            return true;
        }
        // `Up`, `Down` and the page keys walk the matches; the caret keys stay
        // the field's.
        if !k.ctrl && !k.alt && !k.shift {
            let step = match k.code {
                KeyCode::Up => Some((-1, false)),
                KeyCode::Down => Some((1, false)),
                KeyCode::PageUp => Some((-1, true)),
                KeyCode::PageDown => Some((1, true)),
                _ => None,
            };
            if let Some((step, paged)) = step {
                self.move_search_choice(step, paged);
                return true;
            }
        }
        let backspace = matches!(k.code, KeyCode::Backspace | KeyCode::Delete) && !k.ctrl && !k.alt;
        match crate::app::search_key(k) {
            crate::field::FieldEffect::Insert(c) => {
                self.filter.insert(c);
                self.apply_filter();
            }
            crate::field::FieldEffect::Delete => {
                if backspace {
                    self.filter.backspace();
                } else {
                    self.filter.delete();
                }
                self.apply_filter();
            }
            // A caret that moves does not change the needle, so the rows stand.
            crate::field::FieldEffect::Move(n) => {
                if n < 0 {
                    self.filter.left();
                } else {
                    self.filter.right();
                }
            }
            crate::field::FieldEffect::MoveSelect(n) => {
                if n < 0 {
                    self.filter.select_left();
                } else {
                    self.filter.select_right();
                }
            }
            crate::field::FieldEffect::Home => self.filter.home(),
            crate::field::FieldEffect::End => self.filter.end(),
            crate::field::FieldEffect::SelectHome => self.filter.select_home(),
            crate::field::FieldEffect::SelectEnd => self.filter.select_end(),
            crate::field::FieldEffect::SelectAll => self.filter.select_all(),
            crate::field::FieldEffect::Edit(_)
            | crate::field::FieldEffect::Copy
            | crate::field::FieldEffect::Paste
            | crate::field::FieldEffect::Cut => {}
            // `Enter` **applies** the filter: the tree is already filtered as
            // the person types, so `Enter` is the answer "this is what I meant".
            crate::field::FieldEffect::Submit => {
                let chosen = self.search_row;
                self.apply_filter();
                self.search_row = chosen;
                if let Some(name) = self.search_enter_target() {
                    self.connect_from_search(&name);
                }
            }
            // `Esc` closes the filter and puts the tree back.
            crate::field::FieldEffect::Cancel => {
                self.toggle_filter();
            }
            crate::field::FieldEffect::None => return false,
        }
        // No frame is asked for here: the window's own door (`window_press`)
        // asks once per key, and a second ask is a second frame.
        true
    }

    /// Apply the field's text to the tree.
    ///
    /// A search is a **flat list** of the matching hosts, with *Connect to …*
    /// first when the text is a target nobody saved.
    pub fn apply_filter(&mut self) {
        let text = self.filter.value().to_string();
        self.rebuild_filtered_rows();
        // The selection is an **index**, and the filter rebuilds the list under it —
        // so it is given up rather than pointed at whatever row now holds that number.
        // Re-deriving it by label would be better and is not what a filter does: the
        // row a person had selected may be one of the rows the filter just removed,
        // and there is then nothing to select.
        self.selected_row = None;
        // A new needle starts again at the first match.
        self.search_row = 0;
        self.tree = self.visible_tree();
        self.mark_open_rows();
        self.note = match self.filtered_rows.as_ref() {
            None => tr!("status.filter-cleared"),
            Some(rows) if rows.is_empty() => {
                tr!("status.filter-no-match", "text" => &format!("{text:?}").to_string())
            }
            Some(rows) => {
                let shown = rows.len() - usize::from(self.search_view.offer.is_some());
                tr!("status.filter-rows", "shown" => &shown.to_string(), "total" => &self.host_count().to_string())
            }
        };
        self.tree_scroll = 0.0;
    }

    /// Builds `filtered_rows` and `search_view` from the field's text.
    pub(crate) fn rebuild_filtered_rows(&mut self) {
        let text = self.filter.value().to_string();
        if text.trim().is_empty() {
            self.filtered_rows = None;
            self.search_view = crate::sidebar_filter::SearchView::default();
            return;
        }
        let mut rows = filter_rows(&self.all_rows, &self.host_facts, &text, self.filter_mode);
        rows.truncate(self.chrome.filter_max_rows);
        let offer = crate::sidebar_filter::connect_offer(&self.host_facts, !rows.is_empty(), &text);
        self.search_view =
            crate::sidebar_filter::SearchView::of(&rows, &self.host_facts, &text, offer.clone());
        if let Some(target) = offer {
            rows.insert(0, crate::sidebar_filter::offer_row(target));
        }
        self.filtered_rows = Some(rows);
    }

    /// What the search says about its rows, for a painter that builds its own state.
    pub fn search_view(&self) -> &crate::sidebar_filter::SearchView {
        &self.search_view
    }

    /// Whether the tree row at `index` is the search's *Connect to …* row.
    pub fn is_connect_offer(&self, index: usize) -> bool {
        index == 0 && self.filtered_rows.is_some() && self.search_view.offer.is_some()
    }

    /// What Enter does in the search box: the chosen match, which is the
    /// offered target or else the best matching host until the person moves. `None` when nothing is listed.
    fn search_enter_target(&self) -> Option<String> {
        self.tree
            .get(self.search_row)
            .or_else(|| self.tree.first())
            .filter(|row| matches!(row.kind, chrome::RowKind::Session))
            .map(|row| row.label.clone())
    }

    /// Connects to what Enter names, and puts the search away.
    pub(crate) fn connect_from_search(&mut self, name: &str) {
        // What *Connect to …* offered is a target nobody saved: its parts are
        // read before the text goes.
        let unsaved = (self.search_view.offer.as_deref() == Some(name))
            .then(|| crate::sidebar_filter::typed_target(self.filter.value()))
            .flatten();
        let mut directives = Vec::new();
        if let Some(command) = unsaved.as_ref() {
            if let Some(identity) = command.identity_file.clone() {
                directives.push(("IdentityFile".to_string(), identity));
            }
            if let Some(jump) = command.jump.clone() {
                directives.push(("ProxyJump".to_string(), jump));
            }
        }
        // The text is cleared **before** connecting, so a failed connection does not
        // leave the name behind to be pressed again.
        self.filter.clear();
        self.filter_open = false;
        self.apply_filter();
        self.focus = Focus::Terminal;
        let started = self.start_connecting_with(name.trim(), directives);
        if let (Ok(target), Some(command)) = (started, unsaved) {
            self.save_offers_waiting.push((target, command));
        }
        self.hand_keyboard_to_the_opened_session();
    }

    /// The filter's text, for the row drawn at the top of the sidebar.
    ///
    /// The mutable half exists for the **window's own** key handling and for a
    /// test;  has no way to set its whole text, because a field is typed
    /// into one character at a time and a  in production code is how a
    /// caret ends up past the end of a value.
    pub fn filter_field_mut(&mut self) -> &mut crate::field::Field {
        &mut self.filter
    }

    /// Replace the host filter with the selected tag query.
    pub(crate) fn filter_by_tag(&mut self, tag: &str) {
        let filter = self.filter_field_mut();
        filter.clear();
        filter.insert_str(&format!("tag:{tag}"));
        self.apply_filter();
    }

    pub fn filter_field(&self) -> &crate::field::Field {
        &self.filter
    }

    pub fn filter_is_open(&self) -> bool {
        self.filter_open
    }
}
impl TerminalApp {
    /// Drops the matches whose line is **gone**.
    ///
    /// ## A match that slid is dropped, and not moved
    ///
    /// A match whose text is gone is therefore **dropped** — it is not put on another
    /// line's text, which is the worst kind of bug, because it looks right until the
    /// moment it is read.
    ///
    /// ## The check is made when the oldest line moves
    ///
    /// A line can only go away when the history is trimmed or cleared, and both move
    /// the oldest line's id — so the matches are looked at when that number moves and
    /// not on every frame.
    pub(super) fn prune_dead_matches(&mut self) {
        // The match the view is on, **before** the pruning — its line is what says
        // whether it is still there.
        let current = self
            .search_at
            .as_ref()
            .and_then(|(_, at)| self.search_matches.get(*at))
            .map(|m| m.start.line);
        let taken = std::mem::take(&mut self.search_matches);
        let (kept, dropped) = {
            let Some(pane) = self.active_pane() else {
                self.search_matches = taken;
                return;
            };
            let grid = pane.session.terminal().grid();
            let dropped = grid.first_line_id().0;
            let kept: Vec<emuterra_termcore::search::Match> = taken
                .into_iter()
                .filter(|m| grid.line(m.start.line).is_some())
                .collect();
            (kept, dropped)
        };
        if dropped == self.search_pruned_at {
            // Nothing was trimmed: the matches are all still there.
            self.search_matches = kept;
            return;
        }
        self.search_pruned_at = dropped;
        // The position: the match the view was on may be one of the gone ones. It is
        // then the **next** match that is still there — the position is on a match
        // that exists, never on a row the dead match used to be.
        if let (Some(at), Some(id)) = (self.search_at.as_ref().map(|(_, at)| *at), current) {
            if !kept.iter().any(|m| m.start.line == id) {
                let at = at.min(kept.len().saturating_sub(1));
                self.search_at = Some((self.search.value().to_string(), at));
            }
        }
        self.search_matches = kept;
        if self.search_matches.is_empty() {
            self.search_at = None;
        }
    }
}
impl TerminalApp {
    /// The grid's own index of the line a match is on, or `None` when the line is gone.
    ///
    /// The index is the line's place in the text — the history's rows first, the
    /// screen's rows after them — and it is **derived from the id** so that it is
    /// always the line the match names, and never the line that was at that place
    /// when the match was found.
    pub(super) fn match_index(&self, m: Option<emuterra_termcore::search::Match>) -> Option<usize> {
        let m = m?;
        let grid = self.active_pane()?.session.terminal().grid();
        let dropped = grid.first_line_id().0;
        if m.start.line.0 < dropped {
            // The line was trimmed: the match is dropped, not moved.
            return None;
        }
        Some((m.start.line.0 - dropped) as usize)
    }
}
impl TerminalApp {
    // --- the host panel -------------------------------------
    //
    // The panel's **rules** live in `crate::host_details_dialog::HostPanel` and
    // the window only asks; the four methods here are the four things the
    // window has to do that the panel cannot: open it, hand it a button press,
    // hand it a submission, and notice that the reveal has ended.

    /// Hands the window the place the **host panel** gets its facts from.
    ///
    /// The window owns no files and no store, so the caller reads the
    /// settings and hands the paths over.
    pub fn with_host_source(mut self, source: crate::host_details_dialog::HostSource) -> Self {
        // The **ssh config's own problems**, read once at start-up: a person
        // who never opens a menu has to learn that the config is broken, and
        // the strip is where the window says the things a person has to know
        // once.
        //
        // The count is read from the **shared collection** — the one
        // `emt validate` prints — so the strip and the command cannot
        // disagree about it.
        if let Some(note) = self.diagnostics_note(&source.ssh_config) {
            self.note = if self.note.is_empty() {
                note
            } else {
                let said = self.note.clone();
                tr!("status.note-joined", "note" => &said, "added" => &note)
            };
        }
        self.host_source = Some(source);
        self.refresh_bookmarks_damage();
        self
    }

    /// What is wrong with `bookmarks.toml`, when it is there and cannot be read.
    pub fn bookmarks_damage(&self) -> Option<&emuterra_session::bookmarks::BookmarkDamage> {
        self.bookmarks_damage.as_ref()
    }

    /// The sentence the Sessions tab shows for a damaged `bookmarks.toml` — the file, the error
    /// and the newest good backup — with its action, or `None` when the file is fine.
    pub fn bookmarks_empty_state(&self) -> Option<&chrome::EmptyState> {
        self.bookmarks_empty.as_ref()
    }

    /// Looks at `bookmarks.toml` again and keeps what is wrong with it. A file that has *just*
    /// become unreadable is said once on the status strip and in a notice; the sidebar says it
    /// for as long as the tree is empty because of it.
    pub(super) fn refresh_bookmarks_damage(&mut self) {
        let damage = self.bookmark_store().and_then(|store| store.damage());
        if damage == self.bookmarks_damage {
            return;
        }
        self.bookmarks_empty = damage.as_ref().map(|d| {
            let file = emuterra_session::display_path(&d.path);
            match &d.newest_backup {
                Some((_, backup)) => chrome::EmptyState {
                    sentence: tr!(
                        "empty-states.bookmarks-damaged",
                        "file" => &file,
                        "why" => &d.why,
                        "backup" => &emuterra_session::display_path(backup)
                    ),
                    icon: Some(crate::icons::IconId("servers")),
                    action: Some(tr!("empty-states.action.restore-bookmarks")),
                    action2: None,
                    phase: None,
                },
                None => chrome::EmptyState {
                    sentence: tr!(
                        "empty-states.bookmarks-damaged-no-backup",
                        "file" => &file,
                        "why" => &d.why
                    ),
                    icon: Some(crate::icons::IconId("servers")),
                    action: None,
                    action2: None,
                    phase: None,
                },
            }
        });
        if let Some(empty) = &self.bookmarks_empty {
            self.note = empty.sentence.clone();
            let text = empty.sentence.clone();
            self.raise_notice(crate::notice::NoticeKind::Fact, text);
        }
        self.bookmarks_damage = damage;
        self.request_redraw();
    }

    /// *Restore from backup* — `emt bookmark restore`, from the sidebar: the newest backup
    /// that parses replaces the damaged `bookmarks.toml`, which is kept beside it.
    pub fn restore_bookmarks_from_backup(&mut self) -> bool {
        let Some(store) = self.bookmark_store() else {
            return false;
        };
        match store.restore_backup(None) {
            Ok(report) => {
                self.note = tr!(
                    "status.bookmarks-restored",
                    "from" => &emuterra_session::display_path(&report.from),
                    "kept" => &report
                        .kept
                        .as_ref()
                        .map(|p| emuterra_session::display_path(p))
                        .unwrap_or_default()
                );
                self.refresh_tree();
                self.refresh_bookmarks_damage();
                true
            }
            Err(e) => {
                self.note = tr!("status.bookmarks-not-restored", "why" => &e.to_string());
                false
            }
        }
    }

    /// Raises a **notice** — a fact with a lifetime.
    ///
    /// **One door**, because a fact raised from three places is three places
    /// that can forget to be born on the window's clock, and a notice born at
    /// the wrong moment is a notice that ends at the wrong moment.
    ///
    /// The notice **does not take the keyboard**: it is a fact, and the shell
    /// behind it keeps running. It ends by itself, and a person can dismiss
    /// it.
    pub fn raise_notice(&mut self, kind: crate::notice::NoticeKind, text: impl Into<String>) {
        let born = self.notice_clock.now_ms();
        self.notices
            .push(crate::notice::Notice::new(kind, text, born));
        self.request_redraw();
    }

    /// Makes a reversible deletion available until its notice expires.
    pub(crate) fn offer_undo_delete(&mut self, payload: super::UndoDelete, what: &str) {
        self.notices
            .dismiss_kind(crate::notice::NoticeKind::UndoDelete);
        self.undo_delete = Some(payload);
        let born = self.notice_clock.now_ms();
        self.notices.push(crate::notice::Notice::with_ttl(
            crate::notice::NoticeKind::UndoDelete,
            tr!("notice.deleted-undo", "what" => what),
            born,
            std::time::Duration::from_secs(8),
        ));
        self.request_redraw();
    }

    /// Restores the last reversible deletion while its Undo notice is visible.
    pub fn undo_last_delete(&mut self) -> bool {
        if !self.notices.live().iter().any(|notice| {
            notice.kind == crate::notice::NoticeKind::UndoDelete
                && !notice.is_expired(self.notice_clock.now_ms())
        }) {
            return false;
        }
        let Some(payload) = self.undo_delete.take() else {
            return false;
        };
        let result: Result<String, String> = match &payload {
            super::UndoDelete::Bookmark(bookmark) => self
                .bookmark_store()
                .ok_or_else(|| tr!("status.bookmarks-not-writable"))
                .and_then(|store| match store.restore_bookmark(bookmark.clone()) {
                    Ok(true) => Ok(bookmark.name.clone()),
                    Ok(false) => Err(tr!("notice.undo-conflict")),
                    Err(error) => Err(error.to_string()),
                }),
            super::UndoDelete::Folder(folder) => self
                .bookmark_store()
                .ok_or_else(|| tr!("status.bookmarks-not-writable"))
                .and_then(|store| match store.restore_folder(folder.clone()) {
                    Ok(true) => Ok(folder.path.clone()),
                    Ok(false) => Err(tr!("notice.undo-conflict")),
                    Err(error) => Err(error.to_string()),
                }),
            super::UndoDelete::Tunnel { stored, runtime } => self
                .tunnel_store
                .as_ref()
                .ok_or_else(|| tr!("tunnels.no-store"))
                .and_then(|store| match store.restore_tunnel(stored.clone()) {
                    Ok(true) => Ok(()),
                    Ok(false) => Err(tr!("notice.undo-conflict")),
                    Err(error) => Err(error.to_string()),
                })
                .and_then(|_| {
                    if self.add_tunnel(runtime.clone()) {
                        Ok(stored.name.clone())
                    } else {
                        Err(tr!("notice.undo-conflict"))
                    }
                }),
            super::UndoDelete::Macro(macro_) => self
                .macro_store()
                .ok_or_else(|| tr!("status.macros-no-directory"))
                .and_then(|store| match store.list() {
                    Ok(names) if names.iter().any(|name| name == &macro_.name) => {
                        Err(tr!("notice.undo-conflict"))
                    }
                    Ok(_) => store
                        .save(macro_)
                        .map(|_| macro_.name.clone())
                        .map_err(|e| e.to_string()),
                    Err(error) => Err(error.to_string()),
                }),
        };
        match result {
            Ok(what) => {
                self.notices
                    .dismiss_kind(crate::notice::NoticeKind::UndoDelete);
                self.refresh_tree();
                self.refresh_macros();
                self.raise_notice(
                    crate::notice::NoticeKind::Fact,
                    tr!("notice.undo-complete", "what" => &what),
                );
                true
            }
            Err(reason) => {
                self.undo_delete = Some(payload);
                self.note = tr!("notice.undo-failed", "reason" => &reason);
                false
            }
        }
    }

    /// Raises one **notice** for each sentence in `notes` — the config files the window could not
    /// read at start (see [`crate::config_notes`]). They are also on the status strip; the
    /// notice is the one that is seen over the terminal.
    pub fn with_startup_notices(mut self, notes: Vec<String>) -> Self {
        for note in notes {
            self.raise_notice(crate::notice::NoticeKind::Fact, note);
        }
        self
    }

    /// Ends the notices that have **outlived their lifetime**, and says
    /// whether any did.
    ///
    /// Called from the window's **tick** — the one place where time passes —
    /// so a notice ends on the frame the clock says it should.
    pub fn expire_notices(&mut self) -> bool {
        let now = self.notice_clock.now_ms();
        if self.notices.expire(now) == 0 {
            return false;
        }
        if !self
            .notices
            .live()
            .iter()
            .any(|n| n.kind == crate::notice::NoticeKind::UndoDelete)
        {
            self.undo_delete = None;
        }
        self.request_redraw();
        true
    }

    /// The **live notices**, newest first — the ones the chrome draws.
    pub fn notices(&self) -> &[crate::notice::Notice] {
        self.notices.live()
    }

    /// **Dismisses** the notice at `index` (counted from the newest), and says
    /// whether there was one.
    ///
    /// The person's own way out: a notice that could not be dismissed would
    /// be a thing on the screen that nobody could get rid of.
    pub fn dismiss_notice(&mut self, index: usize) -> bool {
        if !self.notices.dismiss(index) {
            return false;
        }
        if !self
            .notices
            .live()
            .iter()
            .any(|n| n.kind == crate::notice::NoticeKind::UndoDelete)
        {
            self.undo_delete = None;
        }
        self.request_redraw();
        true
    }
}
impl TerminalApp {
    /// Whether a point is over the **sidebar** — the tree itself.
    ///
    /// The quick-connect field is **above** the sidebar's band, so it is not
    /// part of it: a right-click on the field is a right-click on the field.
    pub fn over_sidebar(&self, at: (f32, f32)) -> bool {
        let b = chrome::layout(self.last_size, &self.chrome).sidebar;
        at.0 >= b.x && at.0 < b.x + b.w && at.1 >= b.y && at.1 < b.y + b.h
    }

    /// Whether a point is over the **SFTP browser** — the side tab that is
    /// showing the pane, and the sidebar's own band.
    ///
    /// It is asked by the right-click's menu choice and by the click that takes
    /// the keyboard back: while the browser is on screen the sidebar is **not**
    /// the tree, so a right-click there must not offer *Copy* over a host.
    pub fn over_sftp_pane(&self, at: (f32, f32)) -> bool {
        self.side_tab == chrome::SideTab::Sftp && self.sftp.is_some() && self.over_sidebar(at)
    }
}
impl TerminalApp {
    /// Renames the open panes of the host `old` to `new`: the tab's title, the
    /// origin a reconnect or a saved layout dials and the syntax lookup.
    pub fn rename_open_panes(&mut self, old: &str, new: &str) {
        for pane in &mut self.panes {
            if pane.tab.title == old {
                pane.tab.title = new.to_string();
            }
            // The origin is what a saved layout **dials**. A pane that dials an
            // alias (an alias-only bookmark points at it) keeps the alias: the
            // rename changed the bookmark's name, not the host.
            let dials_alias = pane
                .target
                .as_ref()
                .is_some_and(|t| t.name == old && t.command_line.is_empty());
            if let emuterra_session::layout::PaneOrigin::Host { name, .. } = &mut pane.origin {
                if name == old && !dials_alias {
                    *name = new.to_string();
                }
            }
        }
        if let Some(syntax) = self.bookmark_syntax.remove(old) {
            self.bookmark_syntax.insert(new.to_string(), syntax);
        }
        self.request_redraw();
    }
}
impl TerminalApp {
    /// Closes or opens the folder called `label`.
    ///
    /// The scroll is **pulled back** when a folder closes: closing one can make the
    /// tree shorter than the scroll offset, which would leave the sidebar blank with
    /// no way to scroll back up — the window would be stuck.
    pub fn toggle_folder(&mut self, label: &str) -> bool {
        let was_closed = self.is_collapsed(label);
        if was_closed {
            self.collapsed.retain(|c| c != label);
        } else {
            self.collapsed.push(label.to_string());
        }
        // The open/closed mark is derived by `visible_rows` from the same `collapsed`
        // list, so there is nothing to update here — and nothing that can drift.
        let was_selected = self
            .selected_row
            .and_then(|i| self.tree.get(i))
            .map(|r| &r.label);
        let was_selected = was_selected.cloned();
        self.tree = self.visible_tree();
        // The selection follows the row it was on, **by label**, across the rebuild. A
        // folder collapses its children out of the list, so every index below it moves up
        // by one and an index-based selection would silently jump to the next host —
        // which is how a window ends up opening the wrong session.
        self.selected_row =
            was_selected.and_then(|label| self.tree.iter().position(|r| r.label == label));
        self.clamp_scroll();
        self.persist_tree_state();
        !was_closed
    }

    /// Which row of the tree is **selected**, or `None`.
    pub fn selected_row(&self) -> Option<usize> {
        self.selected_row
    }
}
impl TerminalApp {
    /// Scrolls the tree so row `i` is on screen, and reports whether it moved.
    ///
    /// The arithmetic is the painter's: row `i` sits at `i * row_height` inside the
    /// sidebar, and the sidebar's height comes from [`Self::last_size`] because a test
    /// has no window — the same reason [`Self::drag_to`] uses it.
    ///
    /// ## The offset is snapped to a whole row **before** [`Self::clamp_scroll`]
    ///
    /// Because that clamp floors, and a downward reveal needs the ceiling. The measured
    /// case: 82 rows of 20 px in a 788 px sidebar puts the last row's top at 1620, the
    /// sidebar's bottom at 852 and — floored to whole rows — 840, which leaves the last
    /// row 12 px **below** the bottom edge. `clamp_scroll`'s own doc records the same
    /// 12 px from the other direction; here it is the thing that makes a selection
    /// invisible, so the snap happens first and the clamp only bounds it.
    pub(super) fn reveal_row(&mut self, i: usize) -> bool {
        let pitch = self.chrome.tree_row_pitch.max(1.0);
        let band = self.chrome.tree_row_height.max(1.0);
        let sidebar_h = chrome::layout(self.last_size, &self.chrome).sidebar.h;
        // The whole tree fits: nothing to reveal, and a division by a zero sidebar would
        // be the alternative.
        if sidebar_h <= 0.0 || i as f32 * pitch + band <= sidebar_h {
            return false;
        }
        let before = self.tree_scroll;
        let top = i as f32 * pitch;
        let raw = if top < before {
            top
        } else if top + band > before + sidebar_h {
            top + band - sidebar_h
        } else {
            return false;
        };
        let snapped = if raw < before {
            (raw / pitch).floor() * pitch
        } else {
            (raw / pitch).ceil() * pitch
        };
        self.tree_scroll = snapped;
        self.clamp_scroll();
        self.tree_scroll != before
    }

    /// One key press while a tree row is selected. Whether the tree wanted it.
    ///
    /// ## Why it is refused outright when nothing is selected
    ///
    /// Because `Up`, `Down` and `Enter` are **shell** keys. The selection is what
    /// gives the tree the keyboard, and `Esc` ([`TreeKeyEffect::Deselect`]) gives it
    /// back.
    pub fn tree_press(&mut self, key: Key) -> bool {
        // `Esc` from the **tree region** is the way back to the terminal, and it is
        // answered **before** the selection check because an empty tree has no row
        // to deselect and the keyboard would otherwise be stuck there. `Esc` never
        // reaches the program from this region: a person leaving the tree has not
        // asked their shell for anything.
        if self.focus == Focus::Tree && tree_key_of(key) == TreeKey::Escape {
            self.selected_row = None;
            self.focus = Focus::Terminal;
            self.request_redraw();
            return true;
        }
        if self.selected_row.is_none() {
            return false;
        }
        // `Alt+Up` / `Alt+Down`: move the selected row among its siblings —
        // the keyboard's way to do what a drag does (W09).
        if let Key {
            code: code @ (KeyCode::Up | KeyCode::Down),
            ctrl: false,
            alt: true,
            ..
        } = key
        {
            return self.move_selected_row(code == KeyCode::Down);
        }
        let effect = tree_key(self.selected_row, &self.tree, tree_key_of(key));
        match effect {
            TreeKeyEffect::None => return false,
            TreeKeyEffect::Deselect => {
                self.selected_row = None;
                // The region came with the selection: a tree that kept the keyboard
                // after `Esc` would leave `Up` and `Down` dead and every letter on
                // its way to the shell, a half-and-half state.
                if self.focus == Focus::Tree {
                    self.focus = Focus::Terminal;
                }
            }
            TreeKeyEffect::Select(i) => {
                self.select_row(i);
            }
            TreeKeyEffect::Open(i) => {
                // The label is cloned **before** the mutable borrow, for the reason
                // `click_at` gives: a worker thread is handed the name and the borrow
                // checker is right to refuse both at once.
                let Some(name) = self.tree.get(i).map(|r| r.label.clone()) else {
                    return true;
                };
                self.select_row(i);
                let _ = self.start_connecting(&name);
                // The keyboard goes where the session is going: a
                // tree that kept the row selected would open another tab on the
                // next `Enter` and swallow the keys meant for the new shell.
                self.hand_keyboard_to_the_opened_session();
            }
            TreeKeyEffect::Toggle(i) => {
                let Some(name) = self.tree.get(i).map(|r| r.label.clone()) else {
                    return true;
                };
                // `toggle_folder` re-derives the selection by label, so it is set
                // **before** the toggle rather than after.
                self.select_row(i);
                self.toggle_folder(&name);
            }
        }
        self.request_redraw();
        true
    }
}
impl TerminalApp {
    /// Opens a side tab — the body of a click on it, shared with the keyboard.
    pub(super) fn activate_side_tab(&mut self, t: chrome::SideTab) {
        if self.side_tab == t {
            self.toggle_sidebar();
        } else {
            self.show_side_tab(t);
            if t == chrome::SideTab::Sftp && !self.sftp_follow_active() {
                self.open_sftp_pane();
            }
        }
    }

    /// Opens the side tab `t` **without** toggling the sidebar.
    ///
    /// The door the keyboard's "go into this panel" uses: a **click** on the
    /// open tab collapses the sidebar (that is what the click means), and the
    /// keyboard's door must not collapse the panel it is going into.
    pub(super) fn show_side_tab(&mut self, t: chrome::SideTab) {
        if self.side_tab == t {
            return;
        }
        self.side_tab = t;
        if t != chrome::SideTab::Sftp {
            self.sftp_focus = false;
        }
        if t == chrome::SideTab::Macros {
            self.refresh_macros();
        }
    }

    // ── The side panels ────────────────────────────────────────
    //
    // The **Tunnels** and **Macros** side tabs open a panel beside the strip,
    // and the panel's own list and its own buttons were a mouse's business
    // only: `Ctrl+F6` reached the strip and the arrows moved between the four
    // icons, and the panel that opened under an icon took no key at all.
    //
    // The panels are walked the way the **pages** are: the arrows move inside
    // a region, `Tab` moves between the regions, and the focused row wears the
    // **focus ring** — the same ring the tree's row and the tab strip wear,
    // from the same function.

    /// The **side panel** a side tab shows, if it shows one.
    ///
    /// The **tree** (the *Sessions* tab) and the **browser** (the *Sftp* tab)
    /// have their own keys, and the panel under the keyboard is one of the two
    /// panels this window draws beside the strip.
    pub(super) fn side_panel_of(tab: chrome::SideTab) -> Option<SidePanel> {
        match tab {
            chrome::SideTab::Tools => Some(SidePanel::Tunnels),
            chrome::SideTab::Macros => Some(SidePanel::Macros),
            _ => None,
        }
    }

    /// The **rows** the panel holds.
    pub(super) fn panel_row_count(&self, panel: SidePanel) -> usize {
        match panel {
            SidePanel::Tunnels => self.tunnel_panel.len(),
            SidePanel::Macros => self.macro_names.len(),
        }
    }

    /// The **buttons** the panel draws.
    ///
    /// The **macros** panel draws its four actions above the rows, and its
    /// empty state draws the one action that fills it (*Record a macro*). The
    /// **tunnels** panel draws *Add a tunnel…*, under its rows or in its empty
    /// state. A row's *Start* / *Stop* is the row's **action** — the `Enter` of
    /// the row — and not a button of the panel's.
    pub(super) fn panel_button_count(&self, panel: SidePanel) -> usize {
        match panel {
            SidePanel::Tunnels => 1,
            SidePanel::Macros => {
                if self.macro_names.is_empty() && !self.is_recording() {
                    1
                } else {
                    chrome::MacroAction::ALL.len()
                }
            }
        }
    }

    /// Puts the keyboard into the **panel** under the side tab `t`.
    ///
    /// The door the strip's `Tab` and `Down` use. It is the same door for both
    /// panels, and a tab with **no** panel of its own (the tree, the browser)
    /// says so instead of taking the keyboard somewhere else.
    pub(super) fn enter_side_panel(&mut self, t: chrome::SideTab) -> bool {
        let Some(panel) = Self::side_panel_of(t) else {
            return false;
        };
        // The tab is **opened** first: a panel nobody can see is a panel nobody
        // can use, and the strip's icon and the sidebar's content are one thing.
        self.show_side_tab(t);
        self.focus = Focus::Panel;
        // The keyboard starts where there is something to look at: the **rows**
        // when the panel has rows, and the panel's own **button** when it has
        // none (an empty panel's only stop is the action that fills it).
        let rows = self.panel_row_count(panel);
        self.panel_cursor = chrome::PanelKeyboard {
            region: if rows > 0 {
                chrome::PanelRegion::Rows
            } else {
                chrome::PanelRegion::Buttons
            },
            row: 0,
            button: 0,
        };
        self.panel_awaits_rows = rows == 0;
        self.panel_keyboard_clamp(panel);
        self.note = match panel {
            SidePanel::Tunnels => tr!("status.keyboard-tunnels-panel").to_string(),
            SidePanel::Macros => tr!("status.keyboard-macros-panel").to_string(),
        };
        self.request_redraw();
        true
    }

    /// A click on a panel **row** gives the panel the keyboard, on that row.
    ///
    /// The same state [`Self::enter_side_panel`] leaves, with the cursor on the
    /// row that was clicked: the ring is drawn there and the row's keys act on it.
    pub(super) fn panel_take_keyboard_at_row(&mut self, panel: SidePanel, row: usize) {
        if self.modal.is_some() || self.focus == Focus::Modal {
            return;
        }
        self.focus = Focus::Panel;
        self.tab_cursor = None;
        self.panel_cursor = chrome::PanelKeyboard {
            region: chrome::PanelRegion::Rows,
            row,
            button: 0,
        };
        self.panel_keyboard_clamp(panel);
        self.note = match panel {
            SidePanel::Tunnels => tr!("status.keyboard-tunnels-panel").to_string(),
            SidePanel::Macros => tr!("status.keyboard-macros-panel").to_string(),
        };
    }

    /// Where the keyboard is in the side panel, when the panel has it.
    ///
    /// `None` while the panel does not have the keyboard: the focus ring says
    /// where the keys go, and a ring on a panel nobody can type at is a lie.
    pub(super) fn panel_keyboard(&self) -> Option<chrome::PanelKeyboard> {
        (self.focus == Focus::Panel).then_some(self.panel_cursor)
    }

    /// Keeps the keyboard's place **inside** the panel true.
    ///
    /// A panel that lost a row (a tunnel that was deleted, a macro that was
    /// removed) must not leave the keyboard on a row that is not there: the
    /// ring would be drawn on nothing and the actions would work on nothing.
    pub(super) fn panel_keyboard_clamp(&mut self, panel: SidePanel) {
        let rows = self.panel_row_count(panel);
        let buttons = self.panel_button_count(panel);
        self.panel_cursor.row = self.panel_cursor.row.min(rows.saturating_sub(1));
        self.panel_cursor.button = self.panel_cursor.button.min(buttons.saturating_sub(1));
        if self.panel_cursor.region == chrome::PanelRegion::Rows && rows > 0 {
            self.panel_select_row(panel, self.panel_cursor.row);
        }
    }

    /// Keeps the keyboard's place in the panel true when the panel's
    /// **content** changes.
    ///
    /// ## Why the content and not only the cursor
    ///
    /// A panel that gains its first row while the keyboard is in it must take
    /// the keyboard **into** the rows: the arrows move a row, `Enter` acts on
    /// one and the ring is drawn on one. The *Tools* tab's tunnels are the
    /// case — the runtime hands them over **after** the panel is opened, so a
    /// keyboard that went into the panel while it was still empty was left in
    /// the panel's **buttons** region, where there is nothing: the arrows
    /// moved nothing and the ring was drawn nowhere, and the panel looked
    /// frozen to a person who had opened it with the keyboard.
    ///
    /// The other way round is the same rule: a panel that loses its last row
    /// has no row to move to, so the keyboard goes to the panel's buttons.
    ///
    /// **Only while the panel has the keyboard.** A panel nobody is typing at
    /// must not have its selection moved by a refresh that happened to arrive
    /// while it was in the background.
    pub(super) fn panel_keyboard_follow_content(&mut self) {
        if self.focus != Focus::Panel {
            return;
        }
        let Some(panel) = Self::side_panel_of(self.side_tab) else {
            return;
        };
        let rows = self.panel_row_count(panel);
        let buttons = self.panel_button_count(panel);
        // A region with **nothing** in it is not a stop — the same rule
        // [`Self::panel_switch_region`] keeps.
        match self.panel_cursor.region {
            chrome::PanelRegion::Rows if rows == 0 && buttons > 0 => {
                self.panel_cursor.region = chrome::PanelRegion::Buttons;
                self.panel_awaits_rows = true;
            }
            chrome::PanelRegion::Buttons
                if rows > 0 && (buttons == 0 || self.panel_awaits_rows) =>
            {
                self.panel_cursor.region = chrome::PanelRegion::Rows;
            }
            _ => {}
        }
        if rows > 0 {
            self.panel_awaits_rows = false;
        }
        self.panel_keyboard_clamp(panel);
    }

    /// The panel's **selected** row follows the keyboard's row.
    ///
    /// The actions — *Start*, *Stop*, *Play*, *Delete* — work on the selected
    /// row, and a row the keyboard is on that is not the selected one would
    /// make `Enter` do something the person did not point at.
    pub(super) fn panel_select_row(&mut self, panel: SidePanel, index: usize) {
        match panel {
            SidePanel::Tunnels => self.tunnel_panel.select(index),
            SidePanel::Macros => self.select_macro(index),
        }
    }

    /// One key press while a **side panel** has the keyboard.
    ///
    /// The panel's focused region takes the keys it needs, and **every other
    /// key stays with the panel**: a panel is not a field a byte can fall
    /// through, and a stray `e` typed while a person was looking at the
    /// tunnels would start a tunnel nobody asked for.
    ///
    /// The rows take `Up`/`Down`, `Enter`, `F2` (or `E`) and `Delete`; the
    /// buttons take `Left`/`Right` and `Enter`; `Tab` moves between the two
    /// and `Esc` gives the keyboard back to the **side tabs**.
    pub fn panel_press(&mut self, key: Key) -> bool {
        let Some(panel) = Self::side_panel_of(self.side_tab) else {
            return false;
        };
        // The **reorder** of the tunnels' rows: `Alt+Up`/`Alt+Down`
        // move the focused row to another place. It is asked **before** the
        // rule below, because that rule is about the panel's **text** keys —
        // a row's place in a list is not text, and the chords that move a
        // row are the ones a list is moved with.
        //
        // `Ctrl` is the other hand: a person who has both hands on the
        // keyboard moves a row with `Ctrl` and does not reach for `Alt`.
        if (key.alt || key.ctrl) && !key.shift && panel == SidePanel::Tunnels {
            let delta = match key.code {
                KeyCode::Up => -1,
                KeyCode::Down => 1,
                _ => 0,
            };
            if delta != 0 {
                self.reorder_the_tunnel_row(delta);
                self.request_redraw();
                return true;
            }
        }
        if key.ctrl || key.alt {
            return false;
        }
        // The row's **menu** first: `Shift+F10` and the **Menu** key are the
        // two ways into it, and neither is a key the row answers otherwise.
        if self.panel_menu_key(key) {
            return true;
        }
        match key.code {
            KeyCode::Escape => {
                // The keyboard goes back to the **side tabs**: the strip chose
                // the panel, and the strip is where a person goes back to.
                self.focus = Focus::SideTabs;
                self.note = tr!("status.keyboard-side-tabs").to_string();
            }
            KeyCode::Tab | KeyCode::BackTab => {
                let forward = key.code == KeyCode::Tab;
                self.panel_switch_region(panel, forward);
            }
            KeyCode::Up => self.panel_move_row(panel, -1),
            KeyCode::Down => self.panel_move_row(panel, 1),
            KeyCode::Left => self.panel_move_button(panel, -1),
            KeyCode::Right => self.panel_move_button(panel, 1),
            KeyCode::Enter | KeyCode::Char(' ') => self.panel_activate(panel),
            KeyCode::Delete => self.panel_delete_row(panel),
            KeyCode::F(2) => self.panel_edit_row(panel),
            KeyCode::Char('e') | KeyCode::Char('E') => self.panel_edit_row(panel),
            _ => {}
        }
        self.request_redraw();
        true
    }

    /// The panel's **rows**: the row the keyboard is on moves with the arrows.
    pub(super) fn panel_move_row(&mut self, panel: SidePanel, delta: i64) {
        if self.panel_cursor.region != chrome::PanelRegion::Rows {
            // The **buttons** are a row of buttons, and the platform's
            // convention for that is `Left`/`Right` — but the arrows move them
            // too, so a person who reaches for `Down` is not lost.
            self.panel_move_button(panel, delta);
            return;
        }
        let count = self.panel_row_count(panel);
        if count == 0 {
            return;
        }
        let last = count as i64 - 1;
        let next = (self.panel_cursor.row as i64 + delta).clamp(0, last) as usize;
        self.panel_cursor.row = next;
        self.panel_select_row(panel, next);
    }

    /// The panel's **buttons**: the button the keyboard is on moves with the
    /// arrows.
    pub(super) fn panel_move_button(&mut self, panel: SidePanel, delta: i64) {
        if self.panel_cursor.region != chrome::PanelRegion::Buttons {
            return;
        }
        let count = self.panel_button_count(panel);
        if count == 0 {
            return;
        }
        let last = count as i64 - 1;
        let next = (self.panel_cursor.button as i64 + delta).clamp(0, last) as usize;
        self.panel_cursor.button = next;
    }

    /// `Tab` moves from one **region** of the panel to the next.
    ///
    /// A region with **nothing** in it is not a stop: `Tab` on a panel with no
    /// buttons stays on the rows, and the person is told why.
    pub(super) fn panel_switch_region(&mut self, panel: SidePanel, forward: bool) {
        let rows = self.panel_row_count(panel);
        let buttons = self.panel_button_count(panel);
        let other = if forward {
            chrome::PanelRegion::Buttons
        } else {
            chrome::PanelRegion::Rows
        };
        let empty = match other {
            chrome::PanelRegion::Rows => rows == 0,
            chrome::PanelRegion::Buttons => buttons == 0,
        };
        if empty {
            self.note = tr!("status.panel-nothing-else").to_string();
            return;
        }
        self.panel_cursor.region = other;
        self.panel_keyboard_clamp(panel);
    }

    /// `Enter` on the panel's focused stop: the row's action, or the button's.
    pub(super) fn panel_activate(&mut self, panel: SidePanel) {
        match self.panel_cursor.region {
            chrome::PanelRegion::Rows => self.panel_activate_row(panel),
            chrome::PanelRegion::Buttons => self.panel_press_button(panel),
        }
    }

    /// The row's own action: the **tunnels** start or stop, the **macros**
    /// play.
    pub(super) fn panel_activate_row(&mut self, panel: SidePanel) {
        let row = self.panel_cursor.row;
        match panel {
            SidePanel::Tunnels => {
                let Some(view) = self.tunnel_panel.ordered().get(row).copied() else {
                    return;
                };
                let action = chrome::TunnelAction::for_state(view.state);
                self.tunnel_action(row, action);
            }
            SidePanel::Macros => {
                let Some(name) = self.macro_names.get(row).cloned() else {
                    return;
                };
                self.select_macro(row);
                self.play_macro(&name);
            }
        }
    }

    /// The panel's **button**: the same door a click on it uses.
    pub(super) fn panel_press_button(&mut self, panel: SidePanel) {
        match panel {
            SidePanel::Tunnels => {
                // The tunnels panel's only button is *Add a tunnel…*.
                self.open_tunnel_form();
            }
            SidePanel::Macros => {
                let action = chrome::MacroAction::ALL
                    .get(self.panel_cursor.button)
                    .copied()
                    .unwrap_or(chrome::MacroAction::Record);
                self.macro_action(action);
            }
        }
    }

    /// `Delete` on the panel's focused row.
    pub(super) fn panel_delete_row(&mut self, panel: SidePanel) {
        let row = self.panel_cursor.row;
        match panel {
            SidePanel::Tunnels => {
                // The **question** first: a tunnel that is deleted by a
                // keystroke and no question is a tunnel that is gone.
                self.ask_delete_tunnel(row);
            }
            SidePanel::Macros => {
                if row >= self.macro_names.len() {
                    return;
                }
                self.ask_delete_macro(row);
            }
        }
    }

    /// `F2` (or `E`) on the panel's focused row: the row's **edit**.
    pub(super) fn panel_edit_row(&mut self, panel: SidePanel) {
        let row = self.panel_cursor.row;
        match panel {
            SidePanel::Tunnels => {
                self.open_tunnel_edit(row);
            }
            SidePanel::Macros => {
                self.open_macro_steps(row);
            }
        }
    }

    /// `Shift+F10` and the **Menu** key open the focused row's menu.
    ///
    /// The same door the tree's row uses, and for the same reason: a menu only
    /// a mouse can open is a menu a person who chose a row with the keyboard
    /// cannot use.
    pub(super) fn panel_menu_key(&mut self, key: Key) -> bool {
        let chord = key.shift && !key.ctrl && !key.alt && key.code == KeyCode::F(10);
        let menu_key = !key.ctrl && !key.alt && key.code == KeyCode::Menu;
        if !chord && !menu_key {
            return false;
        }
        if self.panel_cursor.region != chrome::PanelRegion::Rows {
            return true;
        }
        let row = self.panel_cursor.row;
        let at = self.panel_row_position(row);
        self.open_context_menu(at);
        true
    }

    /// Where a **panel row** is drawn, in pixels.
    ///
    /// The position comes from the hit map's own band, so the menu opens where
    /// the row is drawn and not where the pointer happens to be — the same rule
    /// [`Self::tree_row_position`] keeps.
    pub(super) fn panel_row_position(&self, row: usize) -> (f32, f32) {
        let band = match self.side_tab {
            chrome::SideTab::Tools => self.hits.as_ref().and_then(|map| {
                map.tunnel_rows
                    .iter()
                    .find(|spot| spot.text.hit == chrome::Hit::TunnelRow(row))
                    .map(|spot| spot.text.band)
            }),
            chrome::SideTab::Macros => self.hits.as_ref().and_then(|map| {
                map.macro_rows
                    .iter()
                    .find(|spot| spot.hit == chrome::Hit::MacroRow(row))
                    .map(|spot| spot.band)
            }),
            _ => None,
        };
        if let Some(band) = band {
            return (band.x + 8.0, band.y + band.h / 2.0);
        }
        let sidebar = chrome::layout(self.last_size, &self.chrome).sidebar;
        (sidebar.x + 8.0, sidebar.y + 8.0)
    }

    /// Moves the keyboard to the next (`step > 0`) or previous region — Terminal →
    /// Tree → Tabs → Terminal.
    ///
    /// ## A panel keeps the keyboard
    ///
    /// `false` while a panel is open: a region key that moved the keyboard out from
    /// under a panel would leave the panel drawn with no keys going to it, and the
    /// status strip says why. `Esc` or the panel's own answer closes it first.
    ///
    /// ## Entering a region gives it something to do
    ///
    /// The **tree** selects its first row when nothing is selected, because the tree's
    /// keys act only on a selected row and a region with no selection would be a
    /// keyboard that moved nowhere. The **strip** puts its cursor on the active tab,
    /// so `Enter` on arrival shows what is already showing and the first `Right` is
    /// the next tab.
    pub fn focus_region(&mut self, step: i8) -> bool {
        if self.modal.is_some() || self.focus == Focus::Modal {
            self.note = tr!("status.close-panel-first");
            return false;
        }
        if self.focus == Focus::Search {
            self.close_search();
        }
        let next = focus_region_next(self.focus, step >= 0);
        self.focus = next;
        match next {
            Focus::Tree => {
                self.tab_cursor = None;
                if self.selected_row.is_none() && !self.tree.is_empty() {
                    self.select_row(0);
                }
            }
            Focus::Tabs => {
                let count = self.tab_count();
                self.tab_cursor = (count > 0).then(|| self.active_tab.min(count - 1));
            }
            Focus::SideTabs => {
                self.tab_cursor = None;
                self.side_tab_cursor = chrome::SIDE_TABS
                    .iter()
                    .position(|t| *t == self.side_tab)
                    .unwrap_or(0);
            }
            _ => {
                self.tab_cursor = None;
            }
        }
        self.note = match next {
            Focus::Tree => tr!("status.keyboard-tree"),
            Focus::Tabs => tr!("status.keyboard-tabs"),
            Focus::SideTabs => tr!("status.keyboard-side-tabs"),
            Focus::Status => tr!("status.keyboard-status"),
            _ => tr!("status.keyboard-terminal"),
        }
        .to_string();
        self.request_redraw();
        true
    }
}
impl TerminalApp {
    /// Keeps the scroll inside the tree, **in whole rows**.
    ///
    /// The rounding is not tidiness: it is what lets the tree's painter and its hit
    /// test agree that a row is either fully on screen or not on screen at all. An
    /// offset of 13.4 px puts the last row half out of the sidebar, and then either
    /// the label is drawn across the sidebar's bottom edge into the terminal, or its
    /// click target steals clicks from whatever is below — depending on which of the
    /// two you clip. Rounding makes the question not arise.
    pub(super) fn clamp_scroll(&mut self) {
        let pitch = self.chrome.tree_row_pitch.max(1.0);
        let band = self.chrome.tree_row_height.max(1.0);
        let sidebar_h = chrome::layout(self.last_size, &self.chrome).sidebar.h;
        // The **filter's row** takes the top of the sidebar, so the tree has
        // one row less to show while it is open. The scroll is clamped
        // against the **tree area** — the band below the filter — and not
        // against the whole sidebar, or the last row would sit under the
        // filter's box. The filter's own band is one row tall and the tree
        // starts one **pitch** below the sidebar's top while it is open, so
        // the pitch is the number the area is clamped against.
        let filter_h = pitch;
        // The **transfer line** takes the sidebar's foot while anything is queued, and
        // the tree ends above it: without this the last bookmark stayed under it.
        let l = chrome::layout(self.last_size, &self.chrome);
        let foot_h = if self.transfer_line_is_shown() {
            chrome::sidebar_transfer_band(&l, &self.chrome).h
        } else {
            0.0
        };
        let tree_h = (sidebar_h - filter_h - foot_h).max(0.0);
        let max = chrome::max_tree_scroll(self.tree.len(), pitch, band, tree_h);
        // The **maximum rounds UP**, the position rounds down.
        //
        // Rounding both the same way loses a row at the end. Measured: 82 rows of
        // 20 px in a 748 px sidebar needs a scroll of 892; floored to whole rows that
        // is 880, and at 880 the **last** row sits 12 px past the bottom edge — so it
        // is never fully visible and, being partly off screen, it is not clickable
        // either. One session of the 81 was unreachable, forever, with the scrollbar
        // correctly drawn and no way to reach it.
        let max_rows = (max / pitch).ceil();
        let clamped = self.tree_scroll.clamp(0.0, max_rows * pitch);
        self.tree_scroll = (clamped / pitch).floor() * pitch;
    }

    /// The tree rows that are **on screen**, after any folder was collapsed and the
    /// scroll applied.
    pub fn visible_tree(&self) -> Vec<TreeRow> {
        // The filter runs over `all_rows`, **before** collapsing, so a group that
        // is closed still filters its children and reopens with them. Filtering
        // after the collapse would make a closed group match or not match by
        // whether it happens to be open.
        let source = self.filtered_rows.as_deref().unwrap_or(&self.all_rows);
        chrome::visible_rows(source, &self.collapsed)
    }

    /// Whether the sidebar's foot shows the transfer line.
    fn transfer_line_is_shown(&self) -> bool {
        self.files
            .as_ref()
            .is_some_and(|tab| super::files::sidebar_transfer_line(tab.queue.rows()).is_some())
    }

    /// How far the tree is scrolled, in pixels.
    pub fn tree_scroll(&self) -> f32 {
        self.tree_scroll
    }

    /// The labels of the folders that are closed.
    pub fn collapsed_folders(&self) -> Vec<String> {
        self.collapsed.clone()
    }

    /// Whether the folder called `label` is closed.
    pub fn is_collapsed(&self, label: &str) -> bool {
        self.collapsed.iter().any(|c| c == label)
    }

    /// The session tree the window is showing, in order.
    ///
    /// Public because the tree **is** the window's contents: a caller that supplied it
    /// needs to read back what is actually on screen, and a `Vec` handed in and never
    /// read again is a value nobody owns.
    pub fn tree(&self) -> &[TreeRow] {
        &self.tree
    }
}
impl TerminalApp {
    /// Whether the pane is a **placeholder** — a host that is not connected.
    pub fn is_placeholder(&self, index: usize) -> bool {
        self.panes
            .get(index)
            .map(|pane| pane.origin.is_host() && !pane.tab.connected)
            .unwrap_or(false)
    }

    /// Asks for the connect of a placeholder pane.
    ///
    /// The connect goes through the window's **own** path, so it is the same
    /// connect a click makes — and the pane that was waiting for it is
    /// remembered, so the session that arrives fills **that** pane and not a
    /// new tab.
    pub fn connect_placeholder(&mut self, index: usize) -> bool {
        let Some(pane) = self.panes.get(index) else {
            return false;
        };
        let id = pane.id;
        if !pane.origin.is_host() || pane.tab.connected {
            return false;
        }
        let name = match pane.origin.host_name() {
            Some(name) => name.to_string(),
            None => return false,
        };
        let (port, user) = match &pane.origin {
            emuterra_session::layout::PaneOrigin::Host { port, user, .. } => (*port, user.clone()),
            _ => (None, None),
        };
        // The target the pane was opened with, when it has one: a quick-connect
        // target has no alias to rebuild it from. With no remembered
        // target (a restored layout) the name is **resolved**, like a typed one: a
        // bookmark or an alias, never dialled as a literal host name. The
        // overrides the layout carries are put on top.
        let remembered = pane.target.clone();
        let target = remembered.unwrap_or_else(|| {
            let mut target = self
                .target_for(&name)
                .unwrap_or_else(|_| crate::connect::ConnectTarget::named(&name));
            if port.is_some() {
                target.port = port;
            }
            if user.is_some() {
                target.user = user;
            }
            target
        });
        let name = target.name.clone();
        let mut refused = None;
        if let Some(state) = self
            .panes
            .get_mut(index)
            .and_then(|pane| pane.reconnect.as_mut())
        {
            if state.in_flight {
                return false;
            }
            state.in_flight = true;
            // Asked for again, by the person or the timer: retries are on
            // until this attempt is refused or dismissed.
            state.dismissed = false;
            state.refused = Default::default();
            refused = Some(std::sync::Arc::clone(&state.refused));
        }
        // The pane is remembered by its **identity**: the answer may come after
        // the panes above it have shifted, and an index that outlived the pane
        // it named would fill another terminal (CODE-A-1).
        self.pending_placeholders.push((name.clone(), id));
        if self.start_connecting_watched(target, refused).is_err() {
            self.pending_placeholders
                .retain(|(waiting, pane)| waiting != &name || *pane != id);
            if let Some(state) = self
                .panes
                .get_mut(index)
                .and_then(|pane| pane.reconnect.as_mut())
            {
                state.in_flight = false;
            }
            return false;
        }
        true
    }

    /// The pane that is waiting for a session with this name, if one is.
    ///
    /// The answer is the pane's **identity**, and the caller resolves it with
    /// [`Self::pane_index_of`]: a pane that is gone means the answer is dropped
    /// rather than written into the pane that took its place.
    pub(super) fn take_placeholder_for(&mut self, name: &str) -> Option<crate::pane_tree::PaneId> {
        let position = self
            .pending_placeholders
            .iter()
            .position(|(waiting, _)| waiting == name)?;
        Some(self.pending_placeholders.remove(position).1)
    }

    /// A **placeholder** pane's `Enter` — the key that asks for the connect.
    ///
    /// The pane is waiting to be connected, so the key that would have been a
    /// shell's `Enter` asks for the connect instead. The check is **before**
    /// the bindings, because `Enter` is a shell key everywhere else and a
    /// check placed after them would never be reached.
    pub(super) fn placeholder_press(&mut self, key: Key) -> bool {
        if key.code == emuterra_termcore::KeyCode::Escape && !key.ctrl && !key.alt {
            let Some(index) = self.active_pane_index() else {
                return false;
            };
            let Some(pane) = self.panes.get_mut(index) else {
                return false;
            };
            if pane.reconnect.is_some() {
                if let Some(state) = pane.reconnect.as_mut() {
                    state.dismissed = true;
                }
                pane.retry_button = None;
                self.note = tr!("session.dismissed-note", "name" => pane.tab.title.as_str());
                self.request_redraw();
                return true;
            }
        }
        // `Enter` — and `R`, the reconnect key of a pane whose session
        // stopped.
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
        if !self.is_placeholder(index) {
            return false;
        }
        self.connect_placeholder(index)
    }
}
impl TerminalApp {
    /// Gives the keyboard to the sidebar's search box, as a click on it does.
    ///
    /// **The click's own path**, so the key and the click cannot disagree: the
    /// tree's selection is dropped (the box and the tree are two places the
    /// keyboard could be, and it is in the box now) and the box is focused.
    pub fn focus_sidebar_search(&mut self) {
        self.selected_row = None;
        self.focus_search_box();
    }

    /// Opens the sidebar and puts the keyboard in the **search box**.
    ///
    /// ## What this is
    ///
    /// The way in to the hosts when the sidebar is **closed**: the Home page
    /// says "Show hosts" and this is what that button does. The sidebar is
    /// opened and the search box takes the keyboard.
    ///
    /// ## The query is **kept**
    ///
    /// The box's text is what a person typed to find a host, and opening a
    /// panel is not a reason to throw it away.
    ///
    /// ## The same action as the chord
    ///
    /// The search chord (`ui.quick_connect_key`) calls this when the sidebar is
    /// closed, so the key and the button are one action.
    pub fn show_hosts(&mut self) {
        if self.chrome.sidebar_collapsed {
            self.toggle_sidebar();
        }
        self.focus_search_box();
    }
}
impl TerminalApp {
    /// Where the keyboard is going.
    pub fn focus(&self) -> Focus {
        self.focus
    }

    /// Puts the keyboard in the sidebar's search box, keeping what is in it
    /// (selected, so the next key replaces it).
    pub fn focus_search_box(&mut self) {
        // A panel gives the keyboard up, for the reason the search does below: two things
        // with the keyboard is a window where the next keystroke goes somewhere the person
        // did not choose.
        if self.modal.is_some() {
            self.close_modal();
        }
        // The scrollback search gives the keyboard up, for the reason
        // [`Self::focus_terminal`] gives: two open fields with one keyboard is a window
        // where the next keystroke goes somewhere the person did not choose.
        if self.focus == Focus::Search {
            self.close_search_state();
        }
        self.filter_open = true;
        self.focus = Focus::Filter;
        if !self.filter.value().is_empty() {
            self.filter.select_all();
        }
    }

    /// Gives the keyboard back to the terminal, and closes the search if it had the
    /// keyboard.
    ///
    /// **And the search, because it is a field**: a click into the shell puts the
    /// keyboard back on the shell, and a field that kept it would swallow every
    /// keystroke after one stray click — the defect
    /// `clicking_anything_else_takes_the_keyboard_back` exists for, with a second field
    /// to trip over.
    pub fn focus_terminal(&mut self) {
        if self.modal.is_some() {
            // A panel goes first, and the search with it: both are "the keyboard was
            // somewhere else, and the person has just clicked into the shell". Two
            // `if`s and not one, because a panel already closed the search when it
            // opened — and a rule that had to know that is a rule two callers could get
            // wrong in opposite ways.
            self.close_modal();
        }
        if self.focus == Focus::Search {
            self.close_search();
            return;
        }
        self.focus = Focus::Terminal;
    }

    /// Collapses the sidebar, or brings it back at the width it had.
    ///
    /// ## Both settings, and both through [`Self::persist`]
    ///
    /// `ui.sidebar_collapsed` always, and `ui.sidebar_width` **only when expanding** —
    /// because that is the moment the width changed. A collapse leaves the width alone in
    /// the file, which is what lets an expand restore it from either the file or the
    /// remembered value, and it is why the two are written with the same call rather than
    /// through a second path.
    ///
    /// ## The note never covers a failed write
    ///
    /// [`Self::persist`] puts the **reason** in the note when it could not write, and this
    /// function only replaces it with "sidebar collapsed" when the write happened. A status
    /// strip that says the sidebar closed beside a width that is not being remembered is a
    /// sentence that is half true, and the half that is false is the half a person cannot
    /// discover on their own.
    ///
    /// ## The terminal is resized too
    ///
    /// The collapse takes the sidebar's width away and gives it to the grid, and a PTY that
    /// is not told shows a terminal full of the wrong program's output until it redraws.
    /// [`Self::apply_size`] is the same guarded call a drag makes, so this sends one resize
    /// and not one per pixel.
    ///
    /// Returns whether the sidebar is collapsed afterwards, so a caller can word its own
    /// message.
    pub fn toggle_sidebar(&mut self) -> bool {
        let was = self.chrome.sidebar_collapsed;
        // The browser's keyboard goes with the sidebar: a collapsed pane
        // cannot be the one a person is typing into.
        self.sftp_focus = false;
        // The remembered width is kept in the **setting's** unit — the number
        // `ui.sidebar_width` holds — and the chrome's width is that number at the
        // interface's scale. Collapsing divides and expanding multiplies, so a
        // collapse-and-restore at 2× comes back at the same drawn width and the write is
        // the setting, not twice it.
        let scale = if self.chrome.scale > 0.0 {
            self.chrome.scale
        } else {
            1.0
        };
        let (collapsed, remembered) = crate::splitter::toggle_collapse(
            was,
            self.chrome.sidebar_width / scale,
            self.sidebar_restore,
        );
        self.sidebar_restore = remembered;
        self.chrome.sidebar_collapsed = collapsed;
        if collapsed {
            // The width is **zeroed** so `chrome.sidebar_width` never disagrees with the
            // flag, and the width to come back to is in `sidebar_restore` — one rule, in
            // one place, which is what `toggle_collapse` is for.
            self.chrome.sidebar_width = 0.0;
        } else {
            self.chrome.sidebar_width = remembered * scale;
            let px = remembered.round().max(0.0) as i64;
            self.persist("ui.sidebar_width", &px.to_string());
        }
        let wrote = self.persist(
            "ui.sidebar_collapsed",
            if collapsed { "true" } else { "false" },
        );
        if wrote {
            self.note = if collapsed {
                tr!("status.sidebar-collapsed")
            } else {
                // Restoring is visible on the screen; a pixel count in the
                // status strip is a developer's note.
                String::new()
            };
        }
        self.apply_size(self.size_now());
        // A hand toggle is the person's, not the auto rule's: it clears the auto mark, and
        // an open while narrow is kept until the window crosses the working width again —
        // no fighting the user.
        self.sidebar_auto_collapsed = false;
        self.sidebar_manual_narrow = !collapsed && self.sidebar_narrow(self.size_now());
        collapsed
    }

    /// Whether `size` is below the working width, in the interface's own units.
    fn sidebar_narrow(&self, size: (u32, u32)) -> bool {
        let scale = if self.chrome.scale > 0.0 {
            self.chrome.scale
        } else {
            1.0
        };
        (size.0 as f32) < SIDEBAR_AUTO_COLLAPSE_WIDTH * scale
    }

    /// Collapses or restores the sidebar in response to the window's width.
    ///
    /// Called with every frame's size; acts only on a **crossing** of
    /// [`SIDEBAR_AUTO_COLLAPSE_WIDTH`] and only while `ui.sidebar_auto_collapse` is on.
    /// The first frame is a baseline ([`Self::sidebar_was_narrow`] is `None`), so a window
    /// opened at a size keeps the persisted preference and a resize is what acts.
    ///
    /// ## The three rules
    ///
    /// * entering narrow with the sidebar open collapses it and remembers the width;
    /// * growing back past the width restores **only an auto collapse** — a manual
    ///   collapse is the person's and is left alone;
    /// * a hand-open while narrow ([`Self::sidebar_manual_narrow`]) is kept until the
    ///   window crosses the width again.
    ///
    /// Nothing here is persisted: the auto collapse is a response to the window's size,
    /// not a preference, so `ui.sidebar_collapsed` keeps whatever the person set by hand
    /// and a restart opens the sidebar the way they left it.
    pub(super) fn sync_sidebar_auto_collapse(&mut self, size: (u32, u32)) {
        let narrow = self.sidebar_narrow(size);
        let was = self.sidebar_was_narrow.replace(narrow);
        if !self.chrome.sidebar_auto_collapse {
            // The switch is off: never auto, and a later turn-on starts from a clean state.
            self.sidebar_auto_collapsed = false;
            self.sidebar_manual_narrow = false;
            return;
        }
        let Some(was_narrow) = was else {
            // The first frame: a baseline, not a crossing.
            return;
        };
        if narrow {
            if !was_narrow {
                // A fresh narrow episode: a hand-open from the last one does not carry over.
                self.sidebar_manual_narrow = false;
            }
            if !self.chrome.sidebar_collapsed && !self.sidebar_manual_narrow {
                self.auto_collapse_sidebar(size);
            }
        } else if was_narrow {
            // Grew back past the working width.
            self.sidebar_manual_narrow = false;
            if self.sidebar_auto_collapsed {
                self.auto_restore_sidebar(size);
            }
        }
    }

    /// The auto rule's collapse: remember the open width, close to the icon rail.
    ///
    /// The same arithmetic as [`Self::toggle_sidebar`] through
    /// [`crate::splitter::toggle_collapse`], but without the persist and the note: this is
    /// the window's response to its size, not a preference the person wrote.
    fn auto_collapse_sidebar(&mut self, size: (u32, u32)) {
        let scale = if self.chrome.scale > 0.0 {
            self.chrome.scale
        } else {
            1.0
        };
        let (collapsed, remembered) = crate::splitter::toggle_collapse(
            false,
            self.chrome.sidebar_width / scale,
            self.sidebar_restore,
        );
        self.sidebar_restore = remembered;
        self.chrome.sidebar_collapsed = collapsed;
        self.chrome.sidebar_width = 0.0;
        self.sidebar_auto_collapsed = true;
        // The browser's keyboard goes with the sidebar, as in the hand toggle.
        self.sftp_focus = false;
        self.apply_size(size);
    }

    /// The auto rule's restore: bring the sidebar back at the width it was closed at.
    fn auto_restore_sidebar(&mut self, size: (u32, u32)) {
        let scale = if self.chrome.scale > 0.0 {
            self.chrome.scale
        } else {
            1.0
        };
        let (collapsed, remembered) =
            crate::splitter::toggle_collapse(true, 0.0, self.sidebar_restore);
        self.sidebar_restore = remembered;
        self.chrome.sidebar_collapsed = collapsed;
        self.chrome.sidebar_width = remembered * scale;
        self.sidebar_auto_collapsed = false;
        self.apply_size(size);
    }

    /// Renames the **active** tab.
    ///
    /// Public because a tab's name comes from where it came from — a session's alias,
    /// or "Local" for the `+` button — and a caller that wants a different name (a
    /// front-end that knows more than the window does) has to be able to say so. The
    /// name lives in `Pane::tab`, so this changes the pane's own title rather than a
    /// separate list of tab labels.
    pub fn retitle_active(&mut self, title: &str) {
        if let Some(pane) = self.active_pane_mut() {
            pane.tab.title = title.to_string();
        }
    }
}
impl TerminalApp {
    /// Whether a pane has produced **any** output.
    ///
    /// Not the same as "has a grid": a grid exists the moment a pane is constructed,
    /// including for one that was never given a process, so it cannot tell a live
    /// shell from an empty one. This is the question a test has to ask when it claims
    /// the `+` button opened something real.
    pub fn pane_has_output(&self, index: usize) -> bool {
        let Some(pane) = self.panes.get(index) else {
            return false;
        };
        emuterra_termcore::Snapshot::of(pane.session.terminal().grid())
            .lines
            .iter()
            .any(|line| line.cells.iter().any(|c| c.text != " "))
    }

    /// The tooltip of a config-problem badge: the badge's sentence and then the
    /// problems of the host's block (`line N: what is wrong`), joined by `; `.
    pub(super) fn config_problem_text(&self, alias: &str, meaning: String) -> String {
        let Some(source) = self.host_source.as_ref() else {
            return meaning;
        };
        let report = emuterra_session::config_report::collect(&source.ssh_config);
        match report.host_problems().get(alias) {
            Some(problems) if !problems.is_empty() => {
                format!("{meaning}: {}", problems.join("; "))
            }
            _ => meaning,
        }
    }
}
impl TerminalApp {
    /// What the click handler is told about the row that was clicked.
    ///
    /// The **label**, not the index, because the handler's job is to connect to
    /// something and a label is what it can hand to `~/.ssh/config`. `None` for
    /// anything that is not a tree row.
    pub(super) fn session_label(&self, hit: chrome::Hit) -> Option<String> {
        match hit {
            chrome::Hit::TreeRow(i) => self.tree.get(i).map(|r| r.label.clone()),
            _ => None,
        }
    }
}
impl TerminalApp {
    /// The row of the matches that `Enter` in the search box opens, while the
    /// box has the keyboard and lists something.
    pub fn search_choice(&self) -> Option<usize> {
        (self.focus == Focus::Filter && self.filtered_rows.is_some() && !self.tree.is_empty())
            .then(|| self.search_row.min(self.tree.len() - 1))
    }

    /// Moves the chosen match by `step` rows, or by that many pages, and
    /// scrolls it into view. The ends hold.
    fn move_search_choice(&mut self, step: isize, paged: bool) {
        let Some(at) = self.search_choice() else {
            return;
        };
        let pitch = self.chrome.tree_row_pitch.max(1.0);
        let height = chrome::layout(self.last_size, &self.chrome).sidebar.h;
        let page = ((height / pitch) as isize).max(1);
        let by = if paged { step * page } else { step };
        let last = self.tree.len() as isize - 1;
        self.search_row = (at as isize + by).clamp(0, last) as usize;
        self.reveal_row(self.search_row);
    }
}
