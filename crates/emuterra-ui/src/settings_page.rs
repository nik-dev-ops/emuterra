//! The Settings **page**'s model and layout — its categories, its group boxes, its
//! rows and the bands it is drawn in.
//!
//! ## Why every fact is the schema's and not a table here
//!
//! A category is one of [`sections::SECTIONS`]; its keys are
//! [`sections::section_keys`]; a key's label is [`label_for`], its box
//! [`group_box`] and its description [`description_for`]; its default, its kind
//! and its allowed values are the [`Spec`] the schema already holds. The page
//! writes none of those facts down, so a key added to the schema appears here
//! with the schema's own words, and a default changed in its one home changes
//! here too. The only rows the page has are the schema's: there is no second
//! list of keys to keep in step.
//!
//! ## Why a category says how many keys it holds
//!
//! The number is [`sections::section_key_count`]'s — measured from the schema,
//! never a table of counts. *About* is the one category that holds no key: it is
//! the build's facts, the notices and the licences, so **zero is its honest
//! count**, not a fault, and [`rows_for`] answers with no group for it.
//!
//! ## Why the boxes are a curated table
//!
//! A property row is two lines — the label over the description — and a category is
//! several boxes. [`PageGroup`] is one box; its legend is the box's **display**
//! word, from the catalogue, and the box itself is a row of
//! [`crate::setting_labels::GROUP_BOXES`]: a name and a list of key prefixes. The
//! table's order is the boxes' order, and the keys inside a box keep the schema's
//! order.
//!
//! ## Why the page does not hold the table
//!
//! Because a second table of boxes is a second answer to "where does this key
//! sit". [`crate::setting_labels::GROUP_BOXES`] is the **one** table, and this
//! page only draws it: [`rows_for`] asks [`group_box`] for each key's box and
//! [`group_title`] for the box's word.
//!
//! ## Why "the page's row order" has one answer
//!
//! The sheet is **box-major**: the boxes in the table's order, the keys inside a
//! box in the schema's order — and that is **not** the schema's own order, because
//! the table's order and the schema's disagree (*Advanced* draws *Export* last,
//! the schema lists its keys first). The scroll is a **row** index in the order
//! the sheet is drawn, so it is `page_boxes`'s index and never
//! [`sections::section_keys`]'s: a second derivation put the jump's scroll past
//! the row the hit selected.
//!
//! ## Why the page opens on *Appearance*, with the tabs focused
//!
//! Because [`sections::DEFAULT_SECTION`] is *Appearance*: it is the section
//! whose changes a person can see without scrolling, and a page that opened on
//! a list of switches would read as a list of switches that do nothing. The
//! keyboard starts on the category tabs because the tabs are the page's first
//! control, and a caret in the search field on opening would make the first
//! letter typed a search for a setting the person cannot see.
//!
//! ## Why the values are pending, and why the model does not judge them
//!
//! The person edits [`SettingsPage::pending`], never the file: a row carries the
//! value on disk ([`PageRow::current`]) and the value typed ([`PageRow::pending`]),
//! and nothing is written until the page commits the batch. The model reaches no
//! verdict of its own: [`SettingsPage::edit_row`] **asks**
//! [`emuterra_session::check_value`] — the one judgement, the same call the
//! writer runs — and [`RowMessage`] carries the answer the row is given, in the
//! person's language and never a second wording of the CLI's sentence.
//!
//! The **spelling** of a value is [`current_value`]'s, here, and the retired
//! dialog calls it: two copies of that match were live at once, and those rules
//! are write-relevant (a list is the TOML array [`Settings::set`] parses), so a
//! rule changed in one copy would have the dialog and the page spell one value
//! two ways.
//!
//! ## Why the search index is held
//!
//! The search reaches **every** key, so the page builds [`SearchEntry`]s from
//! `defaults::SPECS` once, when it is created, and filters that list on each
//! keystroke. The selected category cannot change the index: a search that saw
//! only the category on show would not find the other 400-odd keys.
//!
//! ## Why the search answers only what was asked, and why a hit carries its path
//!
//! [`search_hits`] is a **filter** over that index: an empty query answers
//! nothing, because the page is not a browser of every key. A hit shows the
//! category a person reads and its box's **display** word beside it, both from
//! the catalogue, so the search's path and the box's legend cannot disagree. The
//! description it matches is the schema's own `doc` — the same English the row
//! shows — so a person searching in another language finds a key by its
//! localised label and by its key.

use std::collections::BTreeMap;

use emuterra_session::defaults::{spec_for, Kind, Spec, SPECS};
use emuterra_session::sections::{
    self, choices_of, section_key_count, section_of_or_advanced, SECTIONS,
};
use emuterra_session::{check_value, tr, Settings, ValueOutcome};

use crate::chrome::{self, Band, ChromeConfig, Measurer};
use crate::control_width;
use crate::field::Field;
use crate::pending::pending_value;
use crate::setting_labels::{description_for, group_box, group_title, label_for};
use crate::type_scale::on_grid;
use crate::widgets;

mod layout;
mod layout_fit;
mod layout_types;
mod page_rows;
mod row_values;
mod search;
pub use self::layout::*;
pub use self::layout_fit::*;
pub use self::layout_types::*;
pub use self::page_rows::*;
pub use self::row_values::*;
pub use self::search::*;

/// The catalogue key of the bundled face `terminal.font_family = ""` means.
///
/// The **key** and not the sentence: the sentence is the catalogue's, so a
/// translator can say it in their own words, and the English row of this key
/// is the sentence the page printed before the slice.
///
/// ## Why a font family says it needs a restart, and why this is here
///
/// The four faces are handed to `Window::new` when the event loop starts
/// (`app.rs`), so a family changed mid-run would have to be resolved **and**
/// pushed into the renderer; every other key on the page is re-read by
/// `ChromeConfig::from_settings`. This sentence was the retired panel's, and
/// the page is where the `Default:` line is printed now — one home, and not
/// a copy beside it.
pub const BUNDLED_TERMINAL_FACE: &str = "settings-page.bundled-terminal-face";

/// And `ui.font_family = ""` — the same, one key per face.
pub const BUNDLED_UI_FACE: &str = "settings-page.bundled-ui-face";

/// How the schema's default for `key` is **printed**.
///
/// ## Why the two faces are named and the rest are not
///
/// Printing an empty cell beside them would say the window draws no font, which
/// is the one reading `""` never has. Every other default is printed as it is
/// written in the schema — including the empty ones, because there are none.
///
/// `default` is an **argument** and not read from `SPECS` here, so the caller is
/// the one that decided which key's default this is and a test can ask about any
/// row without the page being open.
///
/// **Moved here from `settings_dialog.rs`**: the panel printed its `Default: …`
/// line through this function, and the page prints the same line. The function
/// and its two sentences went with the panel's last caller rather than being
/// copied beside it.
pub fn shown_default(key: &str, default: &str) -> String {
    match key {
        "terminal.font_family" if default.is_empty() => tr!(BUNDLED_TERMINAL_FACE),
        "ui.font_family" if default.is_empty() => tr!(BUNDLED_UI_FACE),
        _ if default.is_empty() => tr!("settings-page.schema-empty-value"),
        // A boolean is Yes/No (Da/Ne), not the words of the file.
        _ if spec_for(key).is_some_and(|s| s.kind == Kind::Bool) && default == "true" => {
            tr!("settings-value-word-yes")
        }
        _ if spec_for(key).is_some_and(|s| s.kind == Kind::Bool) && default == "false" => {
            tr!("settings-value-word-no")
        }
        // An **enum** says the **same word the select says**: the Reset hint
        // and the option the Reset selects are one thing, and a hint that says
        // `reuse` beside a select that says *Reuse the running window* is two
        // vocabularies for one value.
        //
        // The **same function** the select draws its options with
        // (`crate::setting_labels::value_label`), so the two cannot drift.
        // Only an **enum** goes through it: a free-text key whose value
        // happens to be a word the catalogue knows (`host`, `none`) is a
        // person's own text and stays as it is.
        _ if spec_for(key).is_some_and(|s| s.kind == Kind::Str && s.allowed.is_some()) => {
            crate::setting_labels::value_label(key, default)
        }
        // A long list's default is one entry per line; the hint is one line.
        _ => default.replace('\n', ", "),
    }
}

// The page's `Default:` line and Reset word are the **catalogue's**
// (`settings-page.default-label`, `settings-page.reset`), not constants here:
// the layout measures the localised words and the painter draws them, so a
// Serbian window does not read English and the columns are as wide as the
// Serbian words need.

/// The page's whole state.
///
/// `PartialEq` says *"the same page"* — the same category, the same pending values,
/// the same selection and the same scroll — which is what
/// [`crate::chrome::ChromeState`] compares two frames by.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingsPage {
    /// The selected category: an index into [`sections::SECTIONS`].
    pub category: usize,
    /// The **pending** values, keyed by the schema key. The file holds the
    /// current value until the page commits this map in one batch.
    ///
    /// The map holds a value only while it **differs from what is on disk**:
    /// [`SettingsPage::rows`] drops one that does not, because committing it
    /// would write the value the file already holds. The rule itself is
    /// [`pending_value`]'s, so this page and F4's property sheet cannot answer
    /// it two ways; the page does not keep a copy of the image to enforce it
    /// here — see [`SettingsPage::reset_row`].
    pub pending: BTreeMap<String, String>,
    /// What each row says about the **last write**: a refused
    /// value's row keeps the person's text *and* the CLI's sentence; a written
    /// row carries the clamp's note, if the schema clamped it.
    ///
    /// The map is the page's because the verdict outlives the click: the writer
    /// answers once, per key, and the page shows that answer until the person
    /// edits the row or discards the transaction with Cancel.
    pub messages: BTreeMap<String, RowMessage>,
    /// Why the **last write failed as a whole** — the disk refused it (a read-only directory)
    /// or another writer held the lock — as one sentence for the foot. It is **not** a verdict
    /// on a value, so no row is marked refused for it. Cleared by the next write that works,
    /// by Cancel and by the next edit.
    pub write_failure: Option<String>,
    /// The search field — the **vocabulary's** [`Field`], the same type the row's
    /// edit is.
    ///
    /// The page has **one** field model: the caret, the selection, the insert and
    /// the delete are the field's, so the search and the row's edit cannot answer
    /// "what is being typed" two ways. Its **behaviour** is still the search's: the
    /// query goes to [`search_hits`] over the index and the hits keep the schema's
    /// order.
    pub search: Field,
    /// The hit the search list is **on**, as an index into the hits —
    /// [`search_hits`]' answer for the field's query.
    ///
    /// An index and not a key, because the hits are the model's answer and the
    /// index names one of them, exactly as [`crate::chrome::Hit::PageHit`] does.
    /// `None` is "no selection", and `Enter` then jumps to the **first** hit. The
    /// selection is cleared whenever the query changes: the list an index named is
    /// not the list the next query produces.
    pub hit_selection: Option<usize>,
    /// The *Show technical names* toggle: transient, off by default and **not**
    /// a schema key.
    pub show_technical: bool,
    /// Where the keyboard is inside the page.
    pub focus: PageFocus,
    /// Whether the **category list** has the keyboard.
    ///
    /// The list is where the keyboard is *able* to be — `Left` and `Right`
    /// move between the sections — but the page does **not** open with the
    /// list focused: it opens on the content, and the list's focus ring is
    /// drawn only once the list has actually been used with the keyboard.
    ///
    /// The selected row wears a `surface_3` plate and a **three pixel**
    /// accent bar, and the focus ring is around it **only while the list has
    /// the keyboard**. A page that opened with a bright ring around the
    /// selected section is the picture's defect — the ring said the keyboard
    /// was on the list when it was in the content.
    pub nav_focused: bool,
    /// The first **row** of the selected category the property page shows — the
    /// page's scroll. The layout reads it; the keyboard and the mouse move it.
    pub scroll: usize,
    /// The schema key of the row the page is **on**, when it is on one.
    ///
    /// The page needs a selected row for the search's jump, and
    /// there is **one** way to be on a row — [`SettingsPage::select_row`]. It
    /// is a key and not an index into the category's rows: an index would mean
    /// something else after a category change, and the key is the row's
    /// identity everywhere else in this module.
    pub selected_row: Option<&'static str>,
    /// The first **category** the strip shows — the strip's own scroll.
    pub tab_scroll: usize,
    /// The first **category** the left list shows — the list's own scroll, in
    /// rows. The wheel and the keyboard move it; the layout clamps it.
    pub nav_scroll: usize,
    /// Whether the rows' help is **expanded**.
    ///
    /// Collapsed, which is how the page opens, a row is its label and its
    /// control and the help is the row's tooltip. The disclosure opens the full
    /// sentence under every row.
    pub help_expanded: bool,
    /// The installed families, once a font select has asked for them.
    pub families: Option<std::sync::Arc<crate::fonts::FontFamilies>>,
    /// The font select that is open, if any.
    pub popup: Option<SelectPopup>,
    /// Whether the **last door** said the page may be left.
    ///
    /// A classic property sheet's OK commits **and closes**; Apply commits and
    /// stays. [`crate::app::TerminalApp::settings_commit`] sets it, but
    /// **only** when nothing is pending any more — a refused key keeps its
    /// value, and a page that may be left with a pending value throws it away.
    /// [`crate::app::TerminalApp::settings_apply`] and
    /// [`crate::app::TerminalApp::settings_cancel`] clear it, because both said
    /// *stay*. It says *may be left* and not *left*: the page does not close
    /// itself.
    pub leave_requested: bool,
    /// The row whose **field** is being typed into, and the text typed so far.
    ///
    /// `None` is the ordinary state: the page's rows are **read** with `Up`/`Down`
    /// and a letter is not the page's, so it reaches the shell behind the page.
    /// Pressing `Enter` on a field row opens this, and from that moment the field
    /// owns the printable keys — the same rule the search field has while it has
    /// the caret, and the reason it is a state of its own rather than "the row is
    /// selected": a person who is *looking* at a row is not typing into it.
    ///
    /// The text starts as the row's [`PageRow::value`] — what the row shows — and
    /// is **selected**, so the first printable key replaces it.
    /// `Enter` commits it through [`SettingsPage::edit_row`] with the schema's one
    /// judgement and `Esc` abandons it.
    pub edit: Option<RowEdit>,
    /// The shortcut **capture** armed on a row's field.
    ///
    /// Page state **beside [`SettingsPage::edit`]**, not window state: the
    /// capture is armed when a binding row's field opens and it **dies with
    /// the edit** — on cancel, on leaving the page, on a popup door and on
    /// save. While it is armed the window routes every press here **before**
    /// the field's own keys, the global allowlist and `action_for`, so
    /// `Ctrl+Q` records instead of quitting; the machine is the shared
    /// `emuterra_session::keybinds::Capture` the Keybindings panel uses, so
    /// the two doors cannot disagree.
    pub capture: Option<RowCapture>,
    /// The colour **sheet** open on a row's field.
    ///
    /// Page state beside [`SettingsPage::edit`] and [`SettingsPage::capture`]:
    /// the sheet opens from the colour value or the swatch of a colour row, the
    /// window draws it over the page, and it dies on the page's doors — a
    /// popup's opening, leaving the page, a save. While it is open its own keys
    /// are asked **first**: `Esc` closes the topmost, and the sheet is the
    /// topmost.
    pub colour: Option<RowColour>,
    /// The schema's searchable entries, built once when the page is created.
    index: Vec<SearchEntry>,
}

impl SettingsPage {
    /// The page's opening state: the default category, nothing pending, an
    /// empty search, the technical names hidden and the keyboard on the
    /// category tabs.
    pub fn new() -> Self {
        Self {
            category: default_category(),
            pending: BTreeMap::new(),
            messages: BTreeMap::new(),
            write_failure: None,
            search: Field::with_text(""),
            hit_selection: None,
            show_technical: false,
            focus: PageFocus::Categories,
            nav_focused: false,
            scroll: 0,
            selected_row: None,
            tab_scroll: 0,
            nav_scroll: 0,
            help_expanded: false,
            families: None,
            popup: None,
            leave_requested: false,
            edit: None,
            capture: None,
            colour: None,
            index: schema_index(),
        }
    }

    /// The schema's searchable entries, in the schema's order.
    ///
    /// Every key of `defaults::SPECS` is here exactly once, with the label the
    /// row shows, the schema's own description and the category
    /// [`section_of_or_advanced`] puts it in. The index is the page's because it
    /// is built once; it is the schema's because the page writes none of it
    /// down.
    pub fn search_index(&self) -> &[SearchEntry] {
        &self.index
    }

    /// Puts the page **on** `key`'s row: the category changes to the key's
    /// section and [`SettingsPage::selected_row`] names the key.
    ///
    /// There is **one** way to be on a row. The scroll is set to the
    /// row's position **in the page's own row order** — `page_boxes`'s, the
    /// order the sheet is drawn in — so the jump does not select a row the
    /// person cannot see.
    ///
    /// The order is deliberately not [`sections::section_keys`]'s: the sheet is
    /// group-major — the **curated table's** boxes, and the schema's order
    /// inside each box — so a row's place is the table's and not the schema's.
    ///
    /// `false` when the schema has no such key: a hit is always a schema key,
    /// so this is a caller's mistake rather than a state the page can be in.
    pub fn select_row(&mut self, key: &str) -> bool {
        let Some(spec) = spec_for(key) else {
            return false;
        };
        let category = section_of_or_advanced(spec.key);
        let Some(index) = SECTIONS.iter().position(|name| *name == category) else {
            return false;
        };
        self.category = index;
        self.selected_row = Some(spec.key);
        self.scroll = row_position(category, spec.key).unwrap_or(0);
        true
    }

    /// The groups of `category`, with this page's pending values on the rows.
    ///
    /// [`rows_for`] is the schema's projection and knows nothing about the
    /// person's edits; the page's rows are that projection with a pending value
    /// where [`SettingsPage::pending`] holds one, so a row shows what the page is
    /// about to write. `settings` is the image on disk and is an argument
    /// because the page holds what is pending, not a second copy of the file.
    ///
    /// A pending value **equal to the one on disk** is dropped: committing it
    /// would write the value the file already holds, and a row that showed it as
    /// pending would claim a change nobody made. The map may briefly hold one
    /// while a field is edited; the row is the place the claim is read from.
    pub fn rows(&self, category: &str, settings: &Settings) -> Vec<PageGroup> {
        let mut groups = rows_for(category, settings, self.show_technical);
        for group in &mut groups {
            for row in &mut group.rows {
                // The text the row is **about**: the one being typed into its field
                // while it has the caret, the pending one otherwise. One answer, so
                // the rule below is asked once — a field being typed into shows the
                // text typed so far, and a field that kept showing the old value
                // until `Enter` would hide the edit it is taking.
                let typed = self
                    .edit
                    .as_ref()
                    .filter(|edit| edit.key == row.key)
                    .map(|edit| edit.field.value())
                    .or_else(|| self.pending.get(row.key).map(String::as_str));
                row.pending = typed
                    .and_then(|typed| pending_value(&row.current, typed))
                    .map(str::to_string);
                row.message = self.messages.get(row.key).cloned();
                if row.widget == PageWidget::FontSelect {
                    row.shown = Some(font_value_label(
                        row.key,
                        row.value(),
                        self.families.as_deref(),
                    ));
                }
            }
        }
        groups
    }

    /// The page's rows for the selected category, in the order it **draws** them —
    /// the index space every `Hit::PageRow` and `Hit::PageControl` names.
    ///
    /// The order is the sheet's (box-major, the schema's order inside a box), which
    /// is the order the layout measured and the painter drew; a second list derived
    /// from `section_keys` would be a different order and a click would land on
    /// another row.
    pub fn row_keys(&self, settings: &Settings) -> Vec<&'static str> {
        let category = SECTIONS.get(self.category).copied().unwrap_or("");
        self.rows(category, settings)
            .into_iter()
            .flat_map(|group| group.rows)
            .map(|row| row.key)
            .collect()
    }

    /// The page's row at `index` in [`SettingsPage::row_keys`]' order.
    pub fn row_at(&self, settings: &Settings, index: usize) -> Option<PageRow> {
        let category = SECTIONS.get(self.category).copied()?;
        self.rows(category, settings)
            .into_iter()
            .flat_map(|group| group.rows)
            .nth(index)
    }

    /// Opens the **edit** of the selected row's field, and says whether it did.
    ///
    /// Only the rows drawn with a **field** (`PageWidget::Field`) have an edit to
    /// open: a checkbox is toggled and a combo is stepped by the same key, and a
    /// row without one has nothing to type into. The text starts as the value the
    /// row **shows** ([`PageRow::value`]), so `Enter` on an unchanged field commits
    /// the value the person was looking at and not an empty box.
    pub fn begin_edit(&mut self, settings: &Settings) -> bool {
        let Some(key) = self.selected_row else {
            return false;
        };
        let keys = self.row_keys(settings);
        let Some(index) = keys.iter().position(|row_key| *row_key == key) else {
            return false;
        };
        let Some(row) = self.row_at(settings, index) else {
            return false;
        };
        if row.widget != PageWidget::Field {
            return false;
        }
        // The edit opens with the row's value **selected**, so
        // the first printable key replaces the whole of it — the classic property
        // sheet's rule — and `Esc` leaves the row holding what it held.
        let mut field = Field::with_text(row.value());
        if list_editor_rows(row.key).is_some() {
            // A list editor opens with the caret after its last entry, ready for
            // the next one; selecting the whole list would make the first key
            // erase it.
            field = field.multiline(LIST_EDITOR_MAX_ROWS);
        } else {
            field.select_all();
        }
        self.edit = Some(RowEdit {
            key: row.key,
            field,
            current: row.current.clone(),
            shown: None,
        });
        true
    }

    /// Moves the row selection by `step` rows inside the current category, and
    /// reports whether it moved.
    ///
    /// The clamp is the category's own list: `Down` at the last row stays on it
    /// rather than walking into a category the strip is not showing. The **scroll**
    /// is not moved here — the app reveals the row through the layout, which is the
    /// one place that knows how many rows fit.
    pub fn move_selection(&mut self, settings: &Settings, step: isize) -> bool {
        let keys = self.row_keys(settings);
        if keys.is_empty() {
            return false;
        }
        let current = self
            .selected_row
            .and_then(|key| keys.iter().position(|row_key| *row_key == key));
        let next = match current {
            None => 0,
            Some(index) if step < 0 => index.saturating_sub(step.unsigned_abs()),
            Some(index) => (index + step as usize).min(keys.len() - 1),
        };
        let changed = self.selected_row != Some(keys[next]);
        self.selected_row = Some(keys[next]);
        changed
    }

    /// The hits for the search field's current query, in the schema's order.
    ///
    /// One call for the three readers of the list — the layout, the painter's
    /// list and the selection — so a selected index and a drawn row cannot name
    /// different hits. The query is the **field's** value.
    pub fn hits(&self) -> Vec<SearchHit> {
        search_hits(&self.index, self.search.value())
    }

    /// The value a search result represents, including edits pending on this page.
    pub fn search_value(
        &self,
        category: &str,
        key: &str,
        settings: &emuterra_session::Settings,
    ) -> String {
        self.rows(category, settings)
            .into_iter()
            .flat_map(|group| group.rows)
            .find(|row| row.key == key)
            .map(|row| row.value().to_string())
            .unwrap_or_default()
    }

    /// Moves the hit list's selection by `step` hits, and reports whether it moved.
    ///
    /// The clamp is the **hits'** own list: `Down` at the last hit stays on it,
    /// and a query with no hits has nothing to select. With no selection the first
    /// step lands on the **first** hit — the row a person is looking at — which is
    /// the rule [`SettingsPage::move_selection`] gives the rows.
    pub fn move_hit_selection(&mut self, step: isize) -> bool {
        let len = self.hits().len();
        if len == 0 {
            return false;
        }
        let next = match self.hit_selection {
            None => 0,
            Some(index) if step < 0 => index.saturating_sub(step.unsigned_abs()),
            Some(index) => (index + step as usize).min(len - 1),
        };
        let changed = self.hit_selection != Some(next);
        self.hit_selection = Some(next);
        changed
    }

    /// The hit the list is **on**, or `None` while nothing is selected.
    pub fn selected_hit(&self) -> Option<SearchHit> {
        let index = self.hit_selection?;
        self.hits().into_iter().nth(index)
    }

    /// Drops the selection, because the list it named is gone — a new query, or a
    /// query that was closed.
    pub fn clear_hit_selection(&mut self) {
        self.hit_selection = None;
    }

    /// The page's `Tab` stops, in the order `Tab` walks them.
    ///
    /// The **search field** first, then **every row's control** in the order the
    /// page draws the rows, then the foot's buttons in [`SETTINGS_BUTTONS`]'
    /// order — OK · Cancel. The categories are not here: they are a tab
    /// strip, moved with `Left`/`Right`.
    ///
    /// The rows are the **page's** order ([`SettingsPage::row_keys`]) and not the
    /// schema's, so the stop after the search is the row painted under it.
    pub fn tab_stops(&self, settings: &Settings) -> Vec<PageStop> {
        let rows = self.row_keys(settings).len();
        let mut stops = Vec::with_capacity(1 + rows + SETTINGS_BUTTONS.len());
        stops.push(PageStop::Search);
        stops.extend((0..rows).map(PageStop::Row));
        stops.extend(SETTINGS_BUTTONS.into_iter().map(PageStop::Button));
        stops
    }

    /// Moves the keyboard to the next (`delta > 0`) or previous (`delta < 0`) stop
    /// of [`SettingsPage::tab_stops`], wrapping at both ends, and reports whether
    /// it moved.
    ///
    /// This is the panel's own rule ([`crate::modal::Modal::cycle_focus`]): the
    /// last stop wraps to the first and the first back to the last. The
    /// **categories are not a stop**, so `Tab` from them enters the order at its
    /// first stop and `Shift+Tab` at its last — which is what *"the page has the
    /// focus"* means when the tabs do.
    ///
    /// The scroll is not moved here: the app reveals the row through the frame's
    /// own layout, the one place that knows how many rows fit.
    pub fn cycle_focus(&mut self, settings: &Settings, delta: isize) -> bool {
        let stops = self.tab_stops(settings);
        let n = stops.len();
        if n == 0 {
            return false;
        }
        let step: isize = if delta < 0 { -1 } else { 1 };
        let current = self
            .focus_stop(&stops, settings)
            .map_or(if step < 0 { n as isize } else { -1 }, |index| {
                index as isize
            });
        let next = (current + step).rem_euclid(n as isize) as usize;
        let stop = stops[next];
        self.focus = stop.focus();
        // The **list** keeps its focus only while the keyboard is on it: the
        // `Tab` order leaves the list for the content, and the list's ring
        // goes with it.
        if self.focus != PageFocus::Categories {
            self.nav_focused = false;
        }
        if let PageStop::Row(index) = stop {
            let keys = self.row_keys(settings);
            self.selected_row = keys.get(index).copied().or(self.selected_row);
        }
        true
    }

    /// The place the keyboard's current focus has in `stops`, or `None` when it has
    /// none — the categories are not a stop, and neither is a `Rows` focus with no
    /// row selected before the first `Enter`.
    fn focus_stop(&self, stops: &[PageStop], settings: &Settings) -> Option<usize> {
        match self.focus {
            PageFocus::Categories => None,
            PageFocus::Search => stops.iter().position(|stop| *stop == PageStop::Search),
            PageFocus::Rows => {
                let key = self.selected_row?;
                let keys = self.row_keys(settings);
                let index = keys.iter().position(|row_key| *row_key == key)?;
                stops.iter().position(|stop| *stop == PageStop::Row(index))
            }
            PageFocus::Buttons(button) => stops
                .iter()
                .position(|stop| *stop == PageStop::Button(button)),
        }
    }

    /// The **one** rule that a change to the page clears the leaving flag.
    ///
    /// [`SettingsPage::leave_requested`] says what the **last** thing that happened
    /// to the page said. OK says *may be left*; Apply and Cancel say *stay*; and an
    /// **edit** is a change to the transaction, so it says *stay* too — a person who
    /// pressed OK, changed a row and then left the page must not lose the new value
    /// because the flag was still standing from the press before it.
    ///
    /// It is here and not at the call sites so the pending map and the flag cannot
    /// drift apart: every mutator of the pending values calls it.
    fn note_change(&mut self) {
        self.leave_requested = false;
        self.write_failure = None;
    }

    /// The pending values, in the **schema's order**.
    ///
    /// `pending` is a `BTreeMap`, so its own order is alphabetical. A person
    /// reads the file's order, and the batch is written the way a person would
    /// write it — the order of [`SPECS`], which is also the order
    /// [`schema_index`] and `sections::section_keys` use.
    ///
    /// A key the schema does not have is **not** a pair: the batch's own rule is
    /// that one unknown key aborts the whole write, and the page's rows come from
    /// the schema, so there is nothing to write for one.
    pub fn pending_pairs(&self) -> Vec<(String, String)> {
        SPECS
            .iter()
            .filter_map(|spec| {
                self.pending
                    .get(spec.key)
                    .map(|value| (spec.key.to_string(), value.clone()))
            })
            .collect()
    }

    /// Whether the page holds anything to commit.
    pub fn is_dirty(&self) -> bool {
        !self.pending.is_empty()
    }

    /// The per-row **Reset**: the pending value goes back to the
    /// row's default.
    ///
    /// `current` is the row's value **on disk** ([`PageRow::current`]), and it is
    /// the caller's because the page holds what is pending and **not** a second
    /// copy of the file — [`SettingsPage::rows`] is handed the image for the same
    /// reason. The rule needs it: a default that equals the current value is not
    /// a pending value and is dropped, while a default that **differs** from the
    /// current value is a real change the person made and stays until the commit.
    ///
    /// The Reset's **visibility** is a different rule and is not here:
    /// [`PageRow::is_modified`] compares the row's effective value with the
    /// default, and a Reset appears exactly while that differs.
    ///
    /// Whether the default is a *pending* value is [`pending_value`]'s answer,
    /// the same function [`SettingsPage::rows`] filters with: the rule has one
    /// copy, and F4's property sheet calls it too.
    pub fn reset_row(&mut self, key: &str, current: &str) {
        let Some(spec) = spec_for(key) else {
            return;
        };
        let default = spec.default.to_string();
        match pending_value(current, &default) {
            Some(value) => {
                self.pending.insert(key.to_string(), value.to_string());
            }
            None => {
                self.pending.remove(key);
            }
        }
        // A Reset is a change to the row, so it clears the leaving flag through the
        // one rule — a page that may be left with a reset value would
        // throw it away when its tab closed.
        self.note_change();
    }

    /// The person edited `key`'s field: judges `typed` with
    /// [`emuterra_session::check_value`] and keeps what the row has to show.
    ///
    /// ## One verdict, asked for and not reached
    ///
    /// The judgement is [`check_value`]'s — the **same** call [`Settings::set`]
    /// and [`Settings::update_many`] run — so the row's answer and the writer's
    /// answer cannot disagree: a value the row accepted is a value the batch
    /// writes, and a value the row refused is one the batch refuses with the
    /// **same** sentence. This method decides nothing about a value; it asks.
    ///
    /// ## What each verdict leaves in the field
    ///
    /// - **accepted** — the field holds the text as it was typed, and the row's
    ///   previous message goes: the person has changed the row, so the last
    ///   write's answer is no longer what the row is about;
    /// - **clamped** — the field holds the value the schema **used**, and the row
    ///   says which number and which end it hit (`96.0 is the maximum`). The field
    ///   therefore holds what the batch will write, and the sentence says that
    ///   the schema, and not the person, chose the number;
    /// - **refused** — the field holds the person's **text**, so a refusal does
    ///   not throw away what they wrote, and the row carries the CLI's own
    ///   sentence whole ([`emuterra_session::ConfigError`]'s `Display`, the
    ///   `<set>` placeholder included). One wording of one fact: the row says
    ///   what the shell says for the same value.
    ///
    /// `current` is the value on disk ([`PageRow::current`]), and it is the
    /// caller's for the same reason [`SettingsPage::reset_row`]'s is: the page
    /// holds what is pending and **not** a second copy of the file. It is used
    /// for the one rule [`pending_value`] states — a value equal to the file's
    /// is not pending.
    ///
    /// A key the schema does not have changes nothing: the page's rows come from
    /// the schema, so that is a caller's mistake and not a state the page can be
    /// in.
    pub fn edit_row(&mut self, key: &str, typed: &str, current: &str) {
        let Some(spec) = spec_for(key) else {
            return;
        };
        // One verdict, from the one judgement. The three arms are the writer's
        // arms, not a second reading of them: `check_value` has already decided,
        // and this only says where each answer goes.
        let (shown, message) = match check_value(spec.key, typed) {
            ValueOutcome::Accepted => (typed.to_string(), None),
            ValueOutcome::Clamped { asked, used } => {
                let shown = used.clone();
                (shown, Some(RowMessage::Clamped { asked, used }))
            }
            ValueOutcome::Refused(why) => (
                typed.to_string(),
                Some(RowMessage::Refused {
                    reason: why.to_string(),
                }),
            ),
        };
        // The field's value and the message are one answer each: the rule for
        // "is this pending" is `pending_value`'s, the same one `rows` filters
        // with and F4's sheet will ask.
        match pending_value(current, &shown) {
            Some(value) => {
                self.pending.insert(key.to_string(), value.to_string());
            }
            None => {
                self.pending.remove(key);
            }
        }
        match message {
            Some(message) => {
                self.messages.insert(key.to_string(), message);
            }
            None => {
                self.messages.remove(key);
            }
        }
        // An edit is a change to the transaction, so the page may **not** be left
        // any more (through the one rule).
        self.note_change();
    }

    /// The foot's two sentences, as the page prints them.
    ///
    /// The first is said from `layout`'s `total_rows` and `visible_rows` — the
    /// same numbers the scrollbar's thumb is drawn from — so the sentence cannot
    /// drift from the bar beside it. The second is the pending count: a pending
    /// value is by definition one that differs from what is on disk.
    ///
    /// Both are the **catalogue's**, with the category's display
    /// name as a placeholder, so a Serbian window reads Serbian. The two spaces
    /// between the sentences are the mockup's (`01-settings-page.png`).
    pub fn foot_sentence(&self, _layout: &PageLayout) -> String {
        if let Some(failure) = &self.write_failure {
            return failure.clone();
        }
        match self.pending.len() {
            0 => String::new(),
            changed => emuterra_session::tr!(
                "settings-page.foot-changed",
                "changed" => &changed.to_string()
            ),
        }
    }

    /// Flips the **transient** *Show technical names* view and answers the new
    /// state.
    ///
    /// The flag is the page's **view**, not a setting: there is no schema key for
    /// it, nothing is written, and [`crate::app::TerminalApp::show_settings_page`]
    /// puts it back to off the next time the page is opened — the rule the
    /// retired panel's *Show setting keys* button had, and for the same reason:
    /// the raw key is not something a person is shown by accident.
    pub fn toggle_technical(&mut self) -> bool {
        self.show_technical = !self.show_technical;
        self.show_technical
    }

    /// The focused row's **schema key**, verbatim — what *Copy key* puts on the
    /// clipboard.
    ///
    /// The key and not the label and not the search hit's path: the person is
    /// about to paste it into `emt config get`, and a path is not a key the
    /// command can read. [`SettingsPage::selected_row`] is the page's one answer
    /// to *which row is focused*, so this asks it rather than a
    /// second selection of its own.
    pub fn copy_key(&self) -> Option<&'static str> {
        self.selected_row
    }

    /// How many keys each of the ten categories holds, in
    /// [`sections::SECTIONS`]' order — the number each tab prints.
    ///
    /// The count is [`sections::section_key_count`]'s, so a key added to the
    /// schema moves the count by itself. *About* answers `0`, and that is its
    /// design: it holds the build's facts, the notices and the licences, not
    /// settings.
    pub fn category_key_counts() -> Vec<usize> {
        SECTIONS
            .iter()
            .map(|category| {
                section_key_count(category)
                    - sections::section_keys(category)
                        .iter()
                        .filter(|k| sections::is_internal(k))
                        .count()
            })
            .collect()
    }
}

impl Default for SettingsPage {
    fn default() -> Self {
        Self::new()
    }
}

/// The three buttons at the page's foot, in the order the mockup draws them:
/// **OK · Cancel · Apply**.
///
/// A value and not an index, for the reason `SftpTool` is: an index into a table
/// is a second answer to "which button is this", and a hit that carried one would
/// have to be turned back into a button by whoever handled it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageButton {
    /// **OK**: write the pending values in one batch.
    Ok,
    /// **Cancel**: drop the pending values; nothing is written.
    Cancel,
    /// **Apply**: the same write, and the page stays open.
    Apply,
}

/// Every foot button, **left to right** — the order they are drawn and hit in.
///
/// Microsoft's own guideline puts the action **first**
/// ([Microsoft](https://learn.microsoft.com/en-us/previous-versions/windows/desktop/bb246415(v=vs.85)),
/// [NN/g](https://www.nngroup.com/articles/ok-cancel-or-cancel-ok/)), and the
/// `Tab` order follows the **drawn** order, so the keyboard walks the foot the
/// way it looks.
pub const PAGE_BUTTONS: [PageButton; 3] = [PageButton::Ok, PageButton::Cancel, PageButton::Apply];

/// The Settings page's own foot: **OK · Cancel**.
///
/// The page is a tab, so it is either kept or dropped; the session sheet, which
/// stays open over the work, keeps all of [`PAGE_BUTTONS`].
pub const SETTINGS_BUTTONS: [PageButton; 2] = [PageButton::Ok, PageButton::Cancel];

/// The catalogue rows of the page's **controls**, in the order they are read.
///
/// ## Why one list
///
/// Three readers ask *what does this control say*: the foot buttons take their
/// words from here, the layout and the painter take the Reset and the search's
/// placeholder from here, and the CLI's parity walk reads **this list** to ask
/// what the shell's answer to each control is. A word spelled a second time in
/// a painter would be a control the walk never saw.
///
/// The About category's legend is the Help panel's title
/// ([`crate::help::ABOUT_TITLE`]), because the category and *Help → About* are
/// the same facts and must not be called two different things.
pub const CONTROL_LABEL_KEYS: [&str; 6] = [
    "button-ok",
    "button-cancel",
    "button-apply",
    "settings-page.search-placeholder",
    "settings-page.reset",
    "help.about-title",
];

impl PageButton {
    /// The button's **role** — what it is, and therefore how it is drawn.
    ///
    /// **OK is the page's primary action**: it is what the page exists for, and
    /// the accent fill says so before anybody reads the label. *Cancel* and
    /// *Apply* are ordinary buttons.
    ///
    /// One function, because the page's foot and the session property sheet's
    /// foot are the **same three buttons** and two answers for
    /// "what does OK look like" would be one of them wrong.
    pub fn role(self) -> crate::modal::ButtonRole {
        use crate::modal::ButtonRole;
        match self {
            PageButton::Ok => ButtonRole::Primary,
            PageButton::Cancel | PageButton::Apply => ButtonRole::Secondary,
        }
    }

    /// The button's **name** for the hit dump and a driving script: the word the
    /// `pagebtn` line carries (`ok`, `cancel`, `apply`).
    ///
    /// A name and not the label: the label is localised, and a script that matched
    /// `OK` would be a script that stopped working in Serbian.
    pub fn name(self) -> &'static str {
        match self {
            PageButton::Ok => "ok",
            PageButton::Cancel => "cancel",
            PageButton::Apply => "apply",
        }
    }

    /// The button's label, from the catalogue.
    ///
    /// The three are the catalogue's **common button words** (`button-ok`,
    /// `button-cancel` and `button-apply`), not three new rows with a second
    /// wording for a word the window already says elsewhere. They are read out
    /// of [`CONTROL_LABEL_KEYS`] so the parity walk sees the same three.
    pub fn label(self) -> String {
        emuterra_session::tr!(
            CONTROL_LABEL_KEYS[match self {
                PageButton::Ok => 0,
                PageButton::Cancel => 1,
                PageButton::Apply => 2,
            }]
        )
    }
}

/// The search field's **placeholder** — the page's own word, drawn by the
/// painter and read by the parity walk.
pub fn search_placeholder() -> String {
    emuterra_session::tr!(CONTROL_LABEL_KEYS[3])
}

/// The word on a modified row's **Reset**.
pub fn reset_label() -> String {
    emuterra_session::tr!(CONTROL_LABEL_KEYS[4])
}
