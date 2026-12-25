//! The **Help page** — the key bindings, and a **search** over them.
//!
//! ## What this is
//!
//! The Help **panel** is a floating sheet over the terminal: it takes the
//! keyboard, the terminal behind it stops, and it is thrown away when it
//! closes. The Help **page** is a **tab** in the strip: the terminal behind it
//! keeps running, and every key the page does not want reaches it.
//!
//! ## One home for the rows
//!
//! The rows are the **panel's** rows — `help::PLAN_BINDINGS` resolved through
//! **this person's** bindings, plus the window's own rows, the mouse's rows
//! and the copy mode's rows. The page holds **no** second list:
//! [`binding_rows`] reads the panel's table and the window's bindings, so a
//! row the panel showed and a row the page shows cannot be different.
//!
//! ## Why the rows have a **section**
//!
//! The panel draws four headings — the keyboard, the window, the mouse and the
//! copy mode — and a **search** over a flat list cannot say which of them a
//! hit came from. The section is the heading the row sits under, and the
//! painter draws it when it changes.
//!
//! ## The search is a **filter**
//!
//! An empty query shows **every** row (the Settings page's
//! rule, and the same rule for the same reason): a search that answered an
//! empty query with nothing would be a list of the hits and not a filter over
//! the table.
//!
//! ## The table is **longer than a screen**
//!
//! Fifty rows in four sections, and a terminal band holds a few dozen lines.
//! The page therefore **scrolls**: the scroll is the model's, the layout
//! measures it, and the painter and the hit map read the same bands — so the
//! row that is drawn and the row that is clicked are the same row, and no
//! row is silently cut off at the bottom of the band.

use crate::app::{Binding, Bindings};

/// One row of the Help page: **what** it does, **which keys** do it, and
/// **why** it says so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BindingRow {
    /// The heading the row sits under — the catalogue's key of the section.
    pub section: &'static str,
    /// The action's own name — the design's words, and the copy mode's
    /// catalogue key's words.
    pub action: String,
    /// The keys that do it — **this person's** keys, and not the schema's
    /// defaults.
    pub keys: String,
    /// What the action does — and, for a row with no key yet, **why** it has
    /// none.
    pub description: String,
    /// Whether the row has **no key yet**.
    ///
    /// The page draws such a row in the muted colour: a row that names an
    /// action nobody can press is a fact, and not a lie — but it must not look
    /// like a key that works.
    pub planned: bool,
}

impl BindingRow {
    /// The row's own **line** — the shape the panel's rows had.
    ///
    /// The keys in the first column, the action in the second and the reason
    /// (or the description) in the third, so a row reads the same way
    /// whichever surface draws it.
    pub fn text(&self) -> String {
        format!(
            "  {:<22} {}  {}",
            self.keys,
            self.action,
            self.description.trim_end()
        )
    }
}

/// The **keyboard** section's heading — the catalogue's key.
pub const KEYBOARD_SECTION: &str = crate::help::KEYBOARD_HEADING;
/// The **window** section's heading — the catalogue's key.
pub const WINDOW_SECTION: &str = "help.the-window";
/// The **mouse** section's heading — the catalogue's key.
pub const MOUSE_SECTION: &str = crate::help::MOUSE_HEADING;
/// The **copy mode** section's heading — the catalogue's key.
pub const COPY_MODE_SECTION: &str = "copy-mode.heading";

/// The page's rows as **text**, one line per row, with each section's
/// heading above its first row.
///
/// The **projection** the tests read, and the panel's own shape: the page and
/// this function are the same rows, so a row the page draws and a line this
/// returns cannot be different.
pub fn binding_lines(bindings: &Bindings) -> Vec<String> {
    let mut lines = Vec::new();
    let mut section: Option<&'static str> = None;
    for row in binding_rows(bindings) {
        if section != Some(row.section) {
            section = Some(row.section);
            lines.push(emuterra_session::tr!(row.section).to_string());
        }
        lines.push(row.text());
    }
    lines
}

/// The page's rows — the **panel's** rows, in the panel's order.
///
/// ## Why the panel's table and not the settings' one
///
/// `emuterra_session::keybinds::bindings` is the **settings'** table: one row
/// per schema key, with the key's identifier and where its value came from.
/// The Help panel shows something else.
pub fn binding_rows(bindings: &Bindings) -> Vec<BindingRow> {
    let mut rows = Vec::new();

    for row in crate::help::PLAN_BINDINGS {
        let (keys, description, planned) = match row.route {
            crate::help::Route::Bound(get) => {
                let keys = get(bindings)
                    .iter()
                    .map(Binding::display)
                    .collect::<Vec<_>>()
                    .join(" / ");
                (keys, String::new(), false)
            }
            crate::help::Route::Planned(reason_key) => (
                crate::help::display_sequence(row.sequence),
                emuterra_session::tr!(reason_key).to_string(),
                true,
            ),
        };
        rows.push(BindingRow {
            section: KEYBOARD_SECTION,
            action: row.action(),
            keys,
            description,
            planned,
        });
    }

    rows.push(BindingRow {
        section: WINDOW_SECTION,
        action: emuterra_session::tr!("help.close-the-window").to_string(),
        keys: bindings.quit.display(),
        description: emuterra_session::tr!("help.quit-the-window").to_string(),
        planned: false,
    });
    rows.push(BindingRow {
        section: WINDOW_SECTION,
        action: emuterra_session::tr!("help.this-panel").to_string(),
        keys: crate::help::display_sequence(crate::help::schema_help_key()),
        description: emuterra_session::tr!("help.open-this-page").to_string(),
        planned: false,
    });

    // ── the mouse: what the buttons do ─────────────────────────────────────
    for (key, what) in [
        ("help.mouse.right-click", "help.mouse.right-click-what"),
        ("help.mouse.middle-click", "help.mouse.middle-click-what"),
        ("help.mouse.ctrl-wheel", "help.mouse.ctrl-wheel-what"),
        ("help.mouse.shift-end", "help.mouse.shift-end-what"),
        ("help.mouse.shift-page", "help.mouse.shift-page-what"),
        ("help.mouse.shift-home", "help.mouse.shift-home-what"),
    ] {
        rows.push(BindingRow {
            section: MOUSE_SECTION,
            // The mouse's "keys" are the **gesture**, in the first column; what
            // it does is the second (the gesture is not repeated beside it).
            action: emuterra_session::tr!(what).to_string(),
            keys: emuterra_session::tr!(key).to_string(),
            description: String::new(),
            planned: false,
        });
    }

    // ── the copy mode: its chord and its keys ──────────────────────────────
    rows.push(BindingRow {
        section: COPY_MODE_SECTION,
        action: emuterra_session::tr!("copy-mode.enter").to_string(),
        keys: bindings.copy_mode.display(),
        description: emuterra_session::tr!("copy-mode.note").to_string(),
        planned: false,
    });
    for row in crate::copy_mode::COPY_MODE_KEYS {
        rows.push(BindingRow {
            section: COPY_MODE_SECTION,
            action: emuterra_session::tr!(row.action).to_string(),
            keys: row.keys.to_string(),
            description: String::new(),
            planned: false,
        });
    }

    rows
}

/// The rows of `rows` that `query` matches, in the rows' order.
///
/// ## The **four** fields, case-insensitively
///
/// The **action's name**, the **keys**, the **description** and the
/// **section**.
///
/// The keys are what make a row reachable by the thing a person remembers —
/// the chord — and the description is what makes a row with **no key yet**
/// reachable by the reason it has none.
///
/// The **section** is the heading the row sits under, and it is the fourth
/// field for the same reason: the copy mode's rows say *move one character or
/// one word*, and a person who remembers *copy mode* typed **"copy"** — a
/// word that is in the heading and in no row of its own. Without this field
/// the search would not find the seventeen rows of the section it names.
///
/// ## Why an empty query answers nothing
///
/// The search is a **filter**: an empty query shows **every** row, and the
/// filter's list of hits is empty because nothing was filtered.
pub fn search_hits(rows: &[BindingRow], query: &str) -> Vec<usize> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    rows.iter()
        .enumerate()
        .filter(|(_, row)| {
            row.action.to_lowercase().contains(&needle)
                || row.keys.to_lowercase().contains(&needle)
                || row.description.to_lowercase().contains(&needle)
                || emuterra_session::tr!(row.section)
                    .to_lowercase()
                    .contains(&needle)
        })
        .map(|(index, _)| index)
        .collect()
}

/// Which part of the page the **keyboard** is in.
///
/// Three regions, and the page's own: the **search**, the **rows** and the
/// **About link**.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HelpRegion {
    /// The **search field** — the page's answer to "which chord was that?".
    #[default]
    Search,
    /// The **rows** — the bindings themselves.
    Rows,
    /// The **About link** — the way to the build's facts.
    About,
}

impl HelpRegion {
    /// The regions in the page's **reading order**, and the one after `self`.
    ///
    /// The order is the page's own: the search first (it is what a person who
    /// forgot a chord reaches for), then the rows, then the link.
    pub fn next(self) -> HelpRegion {
        match self {
            HelpRegion::Search => HelpRegion::Rows,
            HelpRegion::Rows => HelpRegion::About,
            HelpRegion::About => HelpRegion::Search,
        }
    }

    /// The region before `self` — the other way round the same order.
    pub fn previous(self) -> HelpRegion {
        match self {
            HelpRegion::Search => HelpRegion::About,
            HelpRegion::Rows => HelpRegion::Search,
            HelpRegion::About => HelpRegion::Rows,
        }
    }
}

/// One **line** of the page: a **heading** above a section, or a **row**.
///
/// A line and not a row: the page draws a heading above the first row of each
/// section, and the headings take a line of the band like the rows do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelpLine {
    /// The heading of a section — the catalogue's key.
    Section(&'static str),
    /// A row of the table — its index in the table.
    Row(usize),
    /// The heading of an **About** section — the index of the section's first
    /// fact in [`HelpPage::about`].
    AboutHeading(usize),
    /// One **About** fact — its index in [`HelpPage::about`].
    AboutFact(usize),
}

/// The **Help page**'s content — what the painter draws and the hit map
/// targets.
///
/// A **projection** and not a second copy: the rows are the table's, the
/// shown list is the search's answer, and the selection is the page's.
#[derive(Debug, Clone, PartialEq)]
pub struct HelpPageView {
    /// Every row of the table.
    pub rows: Vec<BindingRow>,
    /// Every **line** of the table — the headings and the rows, in the order
    /// they are drawn.
    pub lines: Vec<HelpLine>,
    /// The first visible line — the page's **scroll**.
    pub scroll: usize,
    /// What the person has typed into the search.
    ///
    /// A [`crate::field::Field`] and not a `String`: the search is a text
    /// field, and a field has a **caret** — the one thing a person editing a
    /// query needs and the one thing a `String` cannot have.
    pub query: crate::field::Field,
    /// The region the keyboard is in.
    pub focus: HelpRegion,
    /// The **selected** row — the index into `rows`.
    pub selected: Option<usize>,
    /// Whether the page shows the build's facts (**Help → About**) in place of
    /// the shortcuts.
    pub about_open: bool,
    /// The build's facts, the lines [`HelpLine::AboutFact`] index into.
    pub about: Vec<crate::help::AboutFact>,
}

impl HelpPage {
    /// The page's content, for the painter and the hit map.
    pub fn view(&self, rows: Vec<BindingRow>) -> HelpPageView {
        let lines = self.lines(&rows);
        HelpPageView {
            rows,
            lines,
            scroll: self.scroll,
            query: self.query.clone(),
            focus: self.focus,
            selected: self.selected,
            about_open: self.about_open,
            about: self.about.clone(),
        }
    }
}

/// The **Help page**'s own state: the **search**, the **focus**, the
/// **selected** row and the **scroll**.
///
/// ## What the page does **not** hold
///
/// The rows themselves. They are the **panel's** table resolved through the
/// window's bindings, and the window holds both — so the page holds a
/// **search** over them and never a second copy.
#[derive(Debug, Clone, Default)]
pub struct HelpPage {
    /// What the person has typed into the search.
    ///
    /// A [`crate::field::Field`] and not a `String`: the page's search is a
    /// **text field**, with the caret, the arrow keys and the `Backspace`
    /// every other field in the window has — and the whole gesture model
    /// lives in [`crate::field`], so the page's field answers a click the way
    /// the Settings page's and the modal's do.
    query: crate::field::Field,
    /// The region the keyboard is in.
    focus: HelpRegion,
    /// The **selected** row — the index into the rows the page shows.
    selected: Option<usize>,
    /// The first visible **line** — the page's scroll.
    scroll: usize,
    /// Whether the page shows the build's facts instead of the shortcuts.
    about_open: bool,
    /// The build's facts ([`crate::help::about_facts`]).
    about: Vec<crate::help::AboutFact>,
}

impl HelpPage {
    /// The page as it opens: an empty search, the search field, and nothing
    /// selected.
    pub fn new() -> Self {
        Self::default()
    }

    /// What the person has typed.
    pub fn query(&self) -> &str {
        self.query.value()
    }

    /// The **field** the search is — for the window's own key handling and for
    /// a test that has to aim a click at a character.
    pub fn query_field(&self) -> &crate::field::Field {
        &self.query
    }

    /// The mutable half of [`Self::query_field`].
    ///
    /// The mutable half exists for the **window's own** key handling and for a
    /// test; there is no way to set its whole text, because a field is typed
    /// into one character at a time and a `set_text` in production code is how a
    /// caret ends up past the end of a value.
    pub fn query_field_mut(&mut self) -> &mut crate::field::Field {
        &mut self.query
    }

    /// Sets the search.
    ///
    /// ## The selection follows the **rows**
    ///
    /// A query that shows rows **clears** the selection: the row it named is
    /// not among them any more, and a selection of a row nobody can see is a
    /// selection of nothing.
    ///
    /// A query with **no** rows **keeps** it: nothing is shown, so nothing
    /// was lost, and the selection is still there when the person fixes the
    /// typo. A page that threw the selection away on every keystroke would
    /// lose the person's place in the table for the sake of a search that
    /// found nothing.
    ///
    /// The **scroll** goes back to the top: the rows are different rows.
    ///
    /// ## The caret goes to the **end**
    ///
    /// A programmatic set replaces the whole value, so the caret has to move
    /// with it — a field whose caret sat at 0 after a whole-value set would
    /// put the next typed character in front of the value.
    pub fn set_query(&mut self, query: &str, rows: &[BindingRow]) {
        if self.query.value() == query {
            return;
        }
        self.query.set_text(query);
        self.query_changed(rows);
    }

    /// The query **changed** — the rules that follow the text, and only them.
    ///
    /// ## Why this is its own function
    ///
    /// Because the text changes in two ways: a **programmatic** set (the IPC
    /// and the actions path) and a **keystroke** (the person typing). The
    /// first goes through [`Self::set_query`]; the second edits the field and
    /// then asks this. Both must leave the same page behind, so both ask one
    /// function — a second copy of the selection rule would be a second
    /// answer to "what does a keystroke do to the selection".
    pub fn query_changed(&mut self, rows: &[BindingRow]) {
        let no_hits = !self.query.value().trim().is_empty()
            && search_hits(rows, self.query.value()).is_empty();
        if !no_hits {
            self.selected = None;
        }
        self.scroll = 0;
    }

    /// The region the keyboard is in.
    pub fn focus(&self) -> HelpRegion {
        self.focus
    }

    /// Moves the keyboard to `region`.
    pub fn set_focus(&mut self, region: HelpRegion) {
        self.focus = region;
    }

    /// The first visible line — the page's scroll.
    pub fn scroll(&self) -> usize {
        self.scroll
    }

    /// The rows the page shows: the **hits** when there is a query, and
    /// **every** row when there is not.
    ///
    /// The indices are into the **table**, and not into the shown list: a
    /// script that reads the page's rows reads the table's own order.
    pub fn shown_rows(&self, rows: &[BindingRow]) -> Vec<usize> {
        let hits = search_hits(rows, self.query.value());
        if hits.is_empty() && !self.query.value().trim().is_empty() {
            // A query that matched nothing shows **nothing** — and the page
            // says so, so an empty list is not a broken one.
            return Vec::new();
        }
        if self.query.value().trim().is_empty() {
            return (0..rows.len()).collect();
        }
        hits
    }

    /// The table's **lines** — the headings and the rows, in the order they
    /// are drawn.
    ///
    /// A heading is a line of its own, above the first row of its section,
    /// and it is drawn **only** when the section changes: a heading repeated
    /// above every row of its section would be a table of headings.
    pub fn lines(&self, rows: &[BindingRow]) -> Vec<HelpLine> {
        let mut lines = Vec::new();
        if self.about_open {
            // The build's facts, with a heading above each section's first fact.
            let mut shown = None;
            for (index, fact) in self.about.iter().enumerate() {
                if shown != Some(fact.section) {
                    shown = Some(fact.section);
                    lines.push(HelpLine::AboutHeading(index));
                }
                lines.push(HelpLine::AboutFact(index));
            }
            return lines;
        }
        let mut section: Option<&'static str> = None;
        for index in self.shown_rows(rows) {
            let Some(row) = rows.get(index) else {
                continue;
            };
            if section != Some(row.section) {
                section = Some(row.section);
                lines.push(HelpLine::Section(row.section));
            }
            lines.push(HelpLine::Row(index));
        }
        lines
    }

    /// The build's facts the About view lists.
    pub fn about(&self) -> &[crate::help::AboutFact] {
        &self.about
    }

    /// Hands the page the build's facts (computed once from the settings and
    /// paths the window owns).
    pub fn set_about(&mut self, facts: Vec<crate::help::AboutFact>) {
        self.about = facts;
    }

    /// Whether the page shows the build's facts instead of the shortcuts.
    pub fn about_open(&self) -> bool {
        self.about_open
    }

    /// Switches between the shortcuts and the build's facts; the scroll goes
    /// back to the top because the lines are different lines.
    pub fn set_about_open(&mut self, open: bool) {
        if self.about_open != open {
            self.about_open = open;
            self.scroll = 0;
        }
    }

    /// The row the page has **selected**, as an index into the table.
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// Selects the row at `index` (an index into the table).
    pub fn select(&mut self, index: usize) -> bool {
        if self.selected == Some(index) {
            return false;
        }
        self.selected = Some(index);
        true
    }

    /// Moves the selection by `step` rows **within the rows the page shows**.
    ///
    /// The clamp is the shown list's own: `Down` at the last row stays on it,
    /// and a query with no hits has nothing to select.
    pub fn move_selection(&mut self, rows: &[BindingRow], step: isize) -> bool {
        let shown = self.shown_rows(rows);
        if shown.is_empty() {
            return false;
        }
        let current = self
            .selected
            .and_then(|index| shown.iter().position(|row| *row == index));
        let next = match current {
            None => 0,
            Some(position) if step < 0 => position.saturating_sub(step.unsigned_abs()),
            Some(position) => (position + step as usize).min(shown.len() - 1),
        };
        let row = shown[next];
        let changed = self.selected != Some(row);
        self.selected = Some(row);
        changed
    }

    /// Moves the page's **scroll** by `delta` lines, and says whether it
    /// moved.
    ///
    /// The clamp is the table's own: the scroll never goes past the last
    /// line, and it never goes above the first.
    pub fn scroll_by(&mut self, total: usize, delta: isize) -> bool {
        let last = total.saturating_sub(1);
        // The arithmetic is done in `usize` and **not** in `isize`: a cast of a
        // large `total` to `isize` wraps, and a wrapped bound is a panic
        // (`min > max`) in a page's own scroll — the one place a person
        // scrolling a table must not be met with a crash.
        let next = if delta >= 0 {
            self.scroll.saturating_add(delta as usize).min(last)
        } else {
            self.scroll.saturating_sub(delta.unsigned_abs()).min(last)
        };
        if next == self.scroll {
            return false;
        }
        self.scroll = next;
        true
    }

    /// Brings the **selected** row on screen, and says whether the scroll
    /// moved.
    ///
    /// A selection that is not on screen is a selection nobody can see, and
    /// the band is the only place that knows how many lines fit in it.
    pub fn reveal(&mut self, lines: &[HelpLine], visible: usize) -> bool {
        if visible == 0 {
            return false;
        }
        let Some(index) = self.selected else {
            return false;
        };
        let Some(position) = lines.iter().position(|line| *line == HelpLine::Row(index)) else {
            return false;
        };
        let last = lines.len().saturating_sub(visible);
        let next = if position < self.scroll {
            position
        } else if position >= self.scroll + visible {
            position + 1 - visible
        } else {
            self.scroll
        };
        let next = next.min(last);
        if next == self.scroll {
            return false;
        }
        self.scroll = next;
        true
    }

    /// Moves the selection to the **first hit** — the jump a person makes when
    /// they typed a chord and want the row that has it.
    ///
    /// `false` when the query matched nothing: a jump to nothing is not a
    /// jump, and the page says so instead.
    pub fn jump_to_hit(&mut self, rows: &[BindingRow]) -> bool {
        let Some(first) = search_hits(rows, self.query.value()).first().copied() else {
            return false;
        };
        let changed = self.selected != Some(first);
        self.selected = Some(first);
        changed
    }
}

/// What a key did to the Help page.
///
/// The same shape the Settings page's [`crate::settings_page::PageKey`] has,
/// and for the same reason: **the page decides what a key means**, and the
/// window acts on the answer. A key the page does not want is `Pass`, and it
/// reaches the shell behind the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageKey {
    /// The key is **not** the page's — it reaches the shell behind it.
    Pass,
    /// The key is the page's and the page has nothing to do with it.
    Take,
    /// A printable character — the **search field's** text.
    Text(char),
    /// The **backspace** — the search field's own.
    Backspace,
    /// The **delete** — the character **at** the caret goes.
    ///
    /// A key of its own and not a second `Backspace`, because which side of
    /// the caret the key means is the field's business and not the page's.
    Delete,
    /// The caret moves **left**.
    MoveLeft,
    /// The caret moves **right**.
    MoveRight,
    /// The caret goes to the **start** of the query.
    Home,
    /// The caret goes to the **end** of the query.
    End,
    /// The selection moves **up**.
    Up,
    /// The selection moves **down**.
    Down,
    /// The page scrolls **up**.
    PageUp,
    /// The page scrolls **down**.
    PageDown,
    /// The **next** region — `Tab`.
    Next,
    /// The **previous** region — `Shift`+`Tab`.
    Previous,
    /// The focused thing is **activated** — `Enter`.
    Activate,
    /// The focused thing is **left** — `Esc`.
    Leave,
}

/// What the key means to the page, given the region the keyboard is in.
///
/// ## The rule, in one line
///
/// The **focused region** takes the keys it needs, and **every other key
/// reaches the terminal behind the page**. A page is not a keyboard trap.
///
/// ## The search field owns **every** key while it has the caret
///
/// So a letter in the **Search** region is the search's, and a letter in the
/// **Rows** region is the shell's — which is what makes `Esc` worth having:
/// it leaves the search, and the letters go back to the shell.
///
/// ## A modified key is never the page's
///
/// `Ctrl`+`Tab`, `Ctrl`+`Q` and `Ctrl`+`C` are the **window's** and the
/// **program's**, in every region. The page has no chord of its own to take
/// them with.
pub fn page_key(focus: HelpRegion, key: &emuterra_termcore::Key) -> PageKey {
    use emuterra_termcore::KeyCode;
    if key.ctrl || key.alt {
        return PageKey::Pass;
    }
    let text = match key.code {
        KeyCode::Char(c) => Some(c),
        _ => None,
    };
    match focus {
        HelpRegion::Search => match key.code {
            KeyCode::Escape => PageKey::Leave,
            KeyCode::Enter => PageKey::Activate,
            KeyCode::Up => PageKey::Up,
            KeyCode::Down => PageKey::Down,
            KeyCode::PageUp => PageKey::PageUp,
            KeyCode::PageDown => PageKey::PageDown,
            KeyCode::Tab => PageKey::Next,
            KeyCode::BackTab => PageKey::Previous,
            // The **backspace** is the field's: a search a person cannot
            // correct is a search they have to start again.
            KeyCode::Backspace => PageKey::Backspace,
            // The **editing keys** are the field's too: the query is a field
            // with a caret, and a caret that cannot be moved is a caret that
            // is always at the end.
            KeyCode::Delete => PageKey::Delete,
            KeyCode::Left => PageKey::MoveLeft,
            KeyCode::Right => PageKey::MoveRight,
            KeyCode::Home => PageKey::Home,
            KeyCode::End => PageKey::End,
            _ => match text {
                Some(c) => PageKey::Text(c),
                // A field owns every key: the function keys and the rest are
                // the field's silence, not the shell's bytes.
                None => PageKey::Take,
            },
        },
        HelpRegion::Rows => match key.code {
            KeyCode::Up => PageKey::Up,
            KeyCode::Down => PageKey::Down,
            KeyCode::PageUp => PageKey::PageUp,
            KeyCode::PageDown => PageKey::PageDown,
            KeyCode::Enter => PageKey::Activate,
            KeyCode::Escape => PageKey::Leave,
            KeyCode::Tab => PageKey::Next,
            KeyCode::BackTab => PageKey::Previous,
            _ => PageKey::Pass,
        },
        HelpRegion::About => match key.code {
            KeyCode::Enter => PageKey::Activate,
            KeyCode::Escape => PageKey::Leave,
            KeyCode::Tab => PageKey::Next,
            KeyCode::BackTab => PageKey::Previous,
            _ => PageKey::Pass,
        },
    }
}
