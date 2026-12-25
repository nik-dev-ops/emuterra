use super::*;

/// The page's measured bands — everything the painter draws, and nothing it
/// computes.
///
/// ## Why the layout is here and not in `chrome.rs`
///
/// Because the page's **columns** are the page's: a group box, a row's label,
/// its control and its `Default` and `Reset` columns are one composition, and
/// the painter is where that composition is drawn, not where it is decided.
/// `chrome.rs` owns the window's bands and the vocabulary; this module owns the
/// page's, from the vocabulary's measurements.
///
/// ## Why every distance is measured
///
/// The rows are [`widgets::row_height`]'s; the controls are
/// [`control_width::field_width`]'s and the widgets' own bands; the tab strip is
/// the window's tab idiom; the gaps are the density's. The page chooses no
/// pixel of its own, so a denser density or a larger face moves the whole page
/// together.
///
/// ## Why the rows are an argument
///
/// Because the page's rows are the schema's projection **over the image on
/// disk**, and the page does not hold that image: [`SettingsPage::rows`] takes
/// `settings` as an argument for exactly that reason. The caller therefore hands
/// the layout the same groups it hands the painter, and the two cannot disagree
/// about which rows are drawn or in what order.
#[derive(Debug, Clone, PartialEq)]
pub struct PageLayout {
    /// The band the page was given — the terminal band.
    pub page: Band,
    /// The **left category list**: one row per section, a small icon and the
    /// name, the selected one with the accent band. No counts.
    pub nav: PageNav,
    /// The right-hand side: everything that is neither the list nor the foot.
    pub content: Band,
    /// The category's **heading** — one title-size line at the top of the content.
    pub heading: Band,
    /// The page's **close control** — the `✕` at the search line's right end.
    pub close: Band,
    /// The search field, full width of the content (less the close control).
    pub search: widgets::Field,
    /// The Keyboard section's link to the Keybindings dialog, at the heading's
    /// right end while the title's text and the link both fit the line, and on
    /// a line of its own **under** the heading when they do not; empty on
    /// every other section.
    pub keybindings_link: Band,
    /// The **help disclosure** — the toggle that opens or closes the rows'
    /// help. Collapsed, each row's help is one line; the
    /// disclosure opens the full sentence. Empty band on no page.
    pub help_disclosure: Band,
    /// The search's **clear** (×) button inside the well's right end; empty while
    /// the query is empty.
    pub search_clear: Band,
    /// The hits the plate **draws**, in the schema's order — a **window** of
    /// [`SettingsPage::hits`], starting at [`hits_window_start`], so the selected
    /// hit is always on it. Empty when the query is empty or while the search field does not have the focus.
    pub hits: Vec<SearchHit>,
    /// The hits' list: the plate over the property page, under the search
    /// field. `None` when the query is empty or finds nothing, and `None` while the search field does not have the focus.
    pub hits_plate: Option<Band>,
    /// One row per hit, in [`PageLayout::hits`]' order — the bands the painter
    /// draws, cut to the plate's height, each naming the hit's place in the
    /// **whole** list ([`PageHitLayout::index`]).
    pub hit_rows: Vec<PageHitLayout>,
    /// The foot: two sentences and three buttons.
    pub foot: Band,
    /// The foot's sentence, from the foot's left edge to the first button. The
    /// painter ellipsizes the page's words into it; the layout measures the bar
    /// that is left, not the sentence, because the sentence comes from the
    /// catalogue at paint time and its place does not depend on its length.
    pub foot_sentence: Band,
    /// The foot's three buttons, each in its `PAGE_BUTTONS` slot, left to right:
    /// **OK · Cancel · Apply**. A slot is `None` only when the foot is too narrow
    /// for that button — the slot is kept so a dropped button cannot renumber the
    /// others.
    pub foot_buttons: [Option<Band>; PAGE_BUTTONS.len()],
    /// The property page: the visible area, without the scrollbar when one is
    /// drawn.
    pub property: Band,
    /// The scrollbar's whole track, down the property page's right edge.
    pub scrollbar: Band,
    /// The rail inside the track, between the two arrows.
    pub scroll_rail: Band,
    /// The scrollbar's top arrow.
    pub scroll_up: Band,
    /// The scrollbar's bottom arrow.
    pub scroll_down: Band,
    /// The thumb — the size of what is on screen — or `None` when the category
    /// fits and there is nothing to scroll.
    pub scroll_thumb: Option<Band>,
    /// The open font select's list, when one is open and its control is on the
    /// page.
    pub popup: Option<PagePopupLayout>,
    /// The open **colour sheet**, when the page has one (settings-input **T4**).
    pub colour: Option<PageColourLayout>,
    /// The **effective** colour of every drawn row, in the page's flat drawn
    /// order — the index space `Hit::PageRow` names. `Some` on a colour row,
    /// `None` on every other, and it is measured once per frame so the chip,
    /// the accessible name and value and the picker's starting colour read one
    /// answer.
    pub row_colour_hex: Vec<Option<String>>,
    /// The groups, in the model's order.
    pub groups: Vec<PageGroupLayout>,
    /// The height of the whole sheet, which may be taller than the property
    /// page.
    pub content_height: f32,
    /// How many rows (keys) the category holds.
    pub total_rows: usize,
    /// How many of them the property page shows.
    pub visible_rows: usize,
    /// The **applied** scroll: the first visible row, clamped to
    /// `0..=max_scroll`. The page's own [`SettingsPage::scroll`] is the request.
    pub scroll: usize,
    /// The furthest the property page may scroll, in rows.
    pub max_scroll: usize,
    /// Each row's **top**, in the sheet's own coordinates — the coordinates the
    /// scroll's offset is measured in. One entry per row of
    /// [`PageLayout::total_rows`], in the order the page draws them, so
    /// `row_tops[i]` is row `i`'s top and the **group legends** between the rows
    /// are part of it.
    pub row_tops: Vec<f32>,
    /// Each row's bottom after its wrapped description. One entry per row of
    /// [`PageLayout::total_rows`], matching [`Self::row_tops`].
    pub row_bottoms: Vec<f32>,
    /// The fixed control line's height.
    pub row_h: f32,
    /// The page's spacing grid, used to keep scrolled rows on the same grid as
    /// the painter's absolute coordinates.
    pub grid: f32,
    /// The applied scroll's **offset**: the sheet's `y` the property page's top
    /// stands at. It is `0` for the page's first row (whose group legend stands
    /// above it) and a grid-aligned `row_tops[scroll]` for every other one.
    pub offset: f32,
}

impl PageLayout {
    /// The foot button at `(x, y)`, as the window's own hit kind, or `None`.
    ///
    /// The page draws its buttons with the window's button idiom, so the target a
    /// click produces is the window's too: [`chrome::Hit::SettingsButton`] carries
    /// the **button**, and the app answers it with the transaction's own method
    /// ([`crate::app::TerminalApp::press_settings_button`]).
    pub fn button_at(&self, x: f32, y: f32) -> Option<chrome::Hit> {
        self.foot_buttons
            .iter()
            .position(|slot| slot.is_some_and(|band| band.contains((x, y))))
            .map(|index| chrome::Hit::SettingsButton(PAGE_BUTTONS[index]))
    }

    /// The scroll that shows row `index` **whole** on the page, or `None` when the
    /// page already shows it.
    ///
    /// The answer is the page's own geometry — the row's top in
    /// [`Self::row_tops`], the row's height in [`Self::row_h`] and the page's
    /// height in [`Self::property`] — so a row is shown whole or not at all. The
    /// count of rows that fit is **not** the answer: the group legends between the
    /// rows make the rows a list with gaps in it, and a count that ignored the gaps
    /// scrolled the page to a place where the focused row was still off it — a
    /// `Tab` stop whose ring was never drawn.
    ///
    /// The page turns the way the focus moved ([`PageTurn`]), so the ring moves
    /// with every step: a focus that moved down turns the page down and leaves
    /// the row at the page's top, a focus that moved up turns the page up and
    /// leaves the row at the page's foot.
    pub fn scroll_to_show(&self, index: usize, turn: PageTurn) -> Option<usize> {
        let &top = self.row_tops.get(index)?;
        let bottom = *self.row_bottoms.get(index)?;
        // The row is on the page when it is **whole**: the ring is drawn for a row
        // that fits (the painter's own rule), so a half-visible row is a row whose
        // ring nobody sees.
        if top >= self.offset && bottom <= self.offset + self.property.h {
            return None;
        }
        Some(match turn {
            // Down: the page turns down and the row is its **first** row — and
            // when the page cannot scroll that far without leaving blank space
            // under the content, the row is the page's **last** row instead.
            //
            // Without the second case the last rows of a section could not be
            // reached at all: the page's own "do not scroll past the end" rule
            // caps the scroll below them, and a row whose ring is never drawn
            // is a row the keyboard walked to and saw nothing.
            PageTurn::Down => {
                let at_top = index.min(self.max_scroll);
                let offset = self.offset_at(at_top);
                if top >= offset && bottom <= offset + self.property.h {
                    at_top
                } else {
                    self.scroll_with_row_last(top, bottom)
                }
            }
            // Up: the page turns up and the row is its **last** row — the row
            // below it is the one that was on the page.
            PageTurn::Up => self.scroll_with_row_last(top, bottom),
        })
    }

    /// The scroll that leaves the row between `top` and `bottom` as the page's
    /// **last** row: the smallest offset that shows the row whole.
    ///
    /// The offset has to be **at or below** the row's top as well — the row's top
    /// must be on the page, or the page would show the row's bottom without its
    /// top and the ring would be drawn around a row that is not there.
    pub(super) fn scroll_with_row_last(&self, top: f32, bottom: f32) -> usize {
        let wanted = bottom - self.property.h;
        for scroll in 0..=self.max_scroll {
            let offset = self.offset_at(scroll);
            if offset >= wanted && offset <= top {
                return scroll;
            }
        }
        self.max_scroll
    }

    /// The **offset** the scroll `index` shows: the sheet's `y` the property
    /// page's top stands at.
    pub(super) fn offset_at(&self, index: usize) -> f32 {
        if index == 0 {
            return 0.0;
        }
        let max_offset = (self.content_height - self.property.h).max(0.0);
        let requested = self.row_tops.get(index).copied().unwrap_or(0.0);
        let grid = self.grid.max(f32::EPSILON);
        ((requested / grid).floor() * grid).min(max_offset)
    }

    /// Where the pointer's `y` **in the rail** asks the scroll to be, in rows —
    /// the **inverse** of [`page_thumb`].
    ///
    /// The pointer's `y` minus half the thumb is the thumb's **centre**, and the
    /// scroll is the share of the range that centre stands for. A pointer outside
    /// the rail is clamped to its nearest end, because a pointer can leave a 12 px
    /// band mid-drag and the answer has to stay the end it left towards.
    ///
    /// It is the page's own pair and not the window's
    /// (`chrome::scroll_thumb`/`chrome::viewport_for_track_y`): the page scrolls by
    /// **rows** of a sheet, and the window by **history lines** — the same
    /// arithmetic, in different units, and the painter's thumb and this drag must
    /// be the same one.
    pub fn scroll_for_rail_y(&self, y: f32, min_thumb: f32) -> usize {
        page_scroll_at_rail_y(
            self.total_rows,
            self.visible_rows,
            self.max_scroll,
            y - self.scroll_rail.y,
            self.scroll_rail.h,
            min_thumb,
        )
    }
}

/// The page's scrollbar thumb: `(y, height)` **in the rail**, in pixels, or `None`
/// when there is nothing to scroll.
///
/// ## The two halves, and why the caller supplies the range
///
/// The **height** is the share of the content on screen — `visible / total` of the
/// rail, the number the foot prints, clamped at `min_thumb` from below and at the
/// rail from above. The **position** is `scroll / max_scroll` of the travel, so the
/// thumb is at the rail's top when the page is at its first row and at its foot when
/// the page is at [`PageLayout::max_scroll`].
///
/// `max_scroll` is the **layout's** clamped range and not a second
/// `total - visible`: the app clamps the scroll with the layout's number, and a
/// thumb measured from another range would sit at one place while the drag landed on
/// another. That was the defect the tree scrollbar had, and this pair is why the
/// page cannot have it: [`page_scroll_at_rail_y`] is the exact inverse.
///
/// ## Why `visible` is at least one
///
/// A page too short for a single whole row still has content, and a bar that
/// vanished would say the content fits. `visible = 0` therefore counts as one row
/// for the **thumb's** size, exactly as the layout has always done — and `max_scroll
/// = 0` leaves the thumb at the rail's top, because a page that cannot scroll has
/// nowhere else to put it.
pub fn page_thumb(
    total: usize,
    visible: usize,
    max_scroll: usize,
    scroll: usize,
    rail_h: f32,
    min_thumb: f32,
) -> Option<(f32, f32)> {
    if total == 0 || rail_h <= 0.0 {
        return None;
    }
    let shown = visible.max(1);
    let hidden = total.saturating_sub(shown).max(1);
    let content = (hidden + shown) as f32;
    let thumb = (rail_h * shown as f32 / content)
        .max(min_thumb.max(0.0))
        .min(rail_h);
    let travel = (rail_h - thumb).max(0.0);
    let y = if max_scroll == 0 {
        0.0
    } else {
        travel * scroll.min(max_scroll) as f32 / max_scroll as f32
    };
    Some((y, thumb))
}

/// The scroll the pointer at `y` **in the rail** asks for — the exact inverse of
/// [`page_thumb`].
///
/// The pointer's `y` minus half the thumb is the thumb's **centre**, which is what
/// makes grabbing a thumb feel like grabbing it: the thumb follows the pointer and
/// its middle stays under the finger. Both functions take the **same** five facts
/// (`total`, `visible`, `max_scroll`, `rail_h`, `min_thumb`), because a pair that
/// measured the thumb twice could map a `y` onto a travel the drawn thumb does not
/// have.
///
/// A thumb that fills the rail (`travel == 0`) names no place, and the answer is the
/// top: the page stays where it is and there is nothing to drag.
pub fn page_scroll_at_rail_y(
    total: usize,
    visible: usize,
    max_scroll: usize,
    y: f32,
    rail_h: f32,
    min_thumb: f32,
) -> usize {
    let Some((_, thumb)) = page_thumb(total, visible, max_scroll, 0, rail_h, min_thumb) else {
        return 0;
    };
    let travel = (rail_h - thumb).max(0.0);
    if max_scroll == 0 || travel <= 0.0 {
        return 0;
    }
    let centre = (y - thumb * 0.5).clamp(0.0, travel);
    let fraction = centre / travel;
    // The nearest **row**, for the reason `chrome::viewport_for_track_y` gives: the
    // extreme is reached exactly at both ends of the rail, and the last row is not
    // lost to a fraction that rounded away.
    (fraction * max_scroll as f32)
        .round()
        .clamp(0.0, max_scroll as f32) as usize
}

/// One row of the search's list: the hit's identity and the two text bands the
/// painter fills.
///
/// The **label** is left-aligned and the **path** right-aligned, because the
/// list answers two questions at once — *which setting* and *where it lives* —
/// and the two columns keep the paths from colliding with the labels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageHitLayout {
    /// The hit's place in the **whole** hits list — not its place among the rows
    /// the plate drew.
    ///
    /// With a window the two differ, and an index in the drawn
    /// list would make the painter's selected mark, the selection itself and the
    /// mouse's [`crate::chrome::Hit::PageHit`] name **three** different hits.
    pub index: usize,
    /// The schema key — the hit's identity and what the jump selects.
    pub key: &'static str,
    /// The whole row, for the selection and the hover.
    pub row: Band,
    /// The label's place, from the row's left edge to the path's gap.
    pub label: Band,
    /// The path's place, right-aligned in the row.
    pub path: Band,
}

/// One group of the property page.
///
/// A group is **not** a box any more: it is a title, a hairline rule under
/// it and the rows below.
#[derive(Debug, Clone, PartialEq)]
pub struct PageGroupLayout {
    /// The group's **title** — its own line, at the group's own scale.
    pub title: Band,
    /// The **rule** under the title: one pixel of `divider`, as wide as the
    /// group's own content.
    pub rule: Band,
    /// The group's own content band — the rows' place, from the title down.
    ///
    /// The painter draws this and the rows inside it, so a group taller than
    /// the page cannot paint over the window's own bands.
    pub visible: Band,
    /// The group's rows, in the model's order.
    pub rows: Vec<PageRowLayout>,
    /// The **terminal preview** — the picture of the terminal the *Terminal*
    /// page's *Text* box carries.
    ///
    /// `None` on every other group and on every other page: the preview is
    /// the terminal's, and it stands in the box that configures the terminal's
    /// text.
    pub preview: Option<PreviewLayout>,
}

/// The **preview** block of the *Terminal* page's *Text* box.
///
/// The caption names it and the well holds the sample; the two are one band
/// each, and the painter draws them in this order.
#[derive(Debug, Clone, PartialEq)]
pub struct PreviewLayout {
    /// The caption line — the word that says what the picture is.
    pub caption: Band,
    /// The well: the terminal's own background with the sample lines in it.
    pub well: Band,
    /// What the preview draws — the sizes and the colours.
    pub preview: crate::settings_preview::TerminalPreview,
}

/// One row: the label, the control and its unit on the upper line, the
/// description under the control on the lower line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageRowLayout {
    /// The schema key — the row's identity in the model.
    pub key: &'static str,
    /// The upper line: the whole content row.
    pub upper: Band,
    /// The lower line: one help-size text line under it, starting at the control
    /// column.
    pub lower: Band,
    /// The label, in the group's label column (for a checkbox: the text to the
    /// right of the box).
    pub label: Band,
    /// The control, left-aligned in the group's control column.
    pub control: PageControl,
    /// A colour's swatch, left of its hex field; empty for every other row.
    pub swatch: Band,
    /// The unit after a number field (*ms*, *px*); empty when the number has none.
    pub unit: Band,
    /// The description, under the control row.
    pub doc: Band,
    /// How many **lines** the description takes.
    ///
    /// The description is **wrapped**, not cut: a row's own words end in a
    /// sentence, and a sentence with a `…` in it says nothing. The row's
    /// height grows by the lines the description needs.
    pub doc_lines: usize,
    /// The row's message — the clamp's note or the CLI's sentence — in the lower
    /// line's right half when the row has one.
    pub message: Band,
    /// The room right of the reset where `Default: …` may stand.
    pub default: Band,
    /// Where the `Default: …` line itself stands, left-aligned after the reset;
    /// drawn only on a modified row.
    pub default_text: Band,
    /// The reset button — a small icon square after the group's widest control.
    /// The painter draws it only on a modified row, but the band is the same on
    /// every row so the column does not move.
    pub reset: Band,
}

/// The control a row is drawn with, at its measured bands.
///
/// The variants are the vocabulary's own widgets, so the painter asks a widget
/// for its plate and its text instead of re-deriving either.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PageControl {
    /// A checkbox's square well, its tick and the word beside it.
    CheckBox(PageCheckbox),
    /// A combo's well, label and arrow.
    Combo(widgets::Combo),
    /// A field's sunken well and its text.
    Field(widgets::Field),
}

/// A checkbox at its measured bands.
///
/// The tick's place is measured here — the glyph's centred box when the face
/// carries it, the filled square inside the well when it does not — so the
/// painter positions no glyph of its own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageCheckbox {
    /// The vocabulary's checkbox: the box, its edge and whether it is ticked.
    pub widget: widgets::Checkbox,
    /// The word beside the box — *Enabled* — measured by the layout.
    pub word: Band,
    /// The tick glyph's box, when the face has one.
    pub tick: Option<Band>,
    /// The filled square a face without the glyph draws, inside the well.
    pub tick_fill: Band,
}

impl PageCheckbox {
    /// The well's band.
    pub fn box_band(&self) -> Band {
        self.widget.box_band
    }

    /// The box and its word as **one** control, whose right edge is the value
    /// column's.
    pub(super) fn control_band(&self) -> Band {
        Band::at(
            self.widget.box_band.x,
            self.widget.box_band.y,
            (self.word.x + self.word.w - self.widget.box_band.x).max(0.0),
            self.widget.box_band.h,
        )
    }
}

impl PageControl {
    /// The control's **outer** band — the box, the combo's well or the field's
    /// well — whose right edge is the page's value column edge.
    pub fn band(&self) -> Band {
        match self {
            PageControl::CheckBox(checkbox) => checkbox.control_band(),
            PageControl::Combo(combo) => combo.well,
            PageControl::Field(field) => field.well,
        }
    }
}

/// `value` rounded **down** to the grid (a room a control must not exceed).
pub(super) fn floor_grid(value: f32, cfg: &ChromeConfig) -> f32 {
    let unit = cfg.spacing_unit;
    if unit <= 0.0 || !unit.is_finite() {
        value.max(0.0)
    } else {
        ((value.max(0.0)) / unit).floor() * unit
    }
}

/// Half of `extra`, rounded **down** to the grid, so a centred mark stays on it.
pub(super) fn centred(extra: f32, cfg: &ChromeConfig) -> f32 {
    let unit = cfg.spacing_unit;
    let half = (extra * 0.5).max(0.0);
    if unit <= 0.0 || !unit.is_finite() {
        half
    } else {
        (half / unit).floor() * unit
    }
}

/// The size of a **description** and a group title: slightly smaller than the
/// row's own text.
pub fn help_px(m: &Measurer<'_>) -> f32 {
    (m.px * 0.9).max(1.0)
}

/// The size of the category **heading** at the top of the content.
pub fn title_px(m: &Measurer<'_>) -> f32 {
    (m.px * 1.5).max(1.0)
}

/// The left category list's **icon** for a section — a use of the app's own
/// icon set (`assets/icons/MANIFEST.toml`), never a file name.
pub fn section_icon(section: &str) -> &'static str {
    let key = match section {
        "General" => "settings.general",
        "Appearance" => "settings.appearance",
        "Terminal" => "settings.terminal",
        "Mouse" => "settings.mouse",
        "Keyboard" => "settings.keyboard",
        "Shell" => "settings.shell",
        "SSH" => "settings.ssh",
        "Transfer" => "settings.transfer",
        "Tunnels" => "settings.tunnels",
        "AI" => "settings.ai",
        "Search" => "settings.search",
        "Advanced" => "settings.advanced",
        _ => "settings.general",
    };
    emuterra_viewmodel::icon_map::icon_for_key(key)
        .map(|id| id.0)
        .unwrap_or("settings")
}

/// The catalogue row of the unit a number is counted in, from the schema's own
/// key-suffix convention (`…_ms`, `…_px`, `…_lines`), or `None` for a number
/// that has no unit (a count, a ratio, a factor).
pub(super) fn unit_row(key: &str) -> Option<&'static str> {
    let spec = spec_for(key)?;
    if !matches!(spec.kind, Kind::Int | Kind::Float) {
        return None;
    }
    let last = key.rsplit('.').next().unwrap_or(key);
    const UNITS: [(&str, &str); 14] = [
        ("_ms", "settings-page.unit-ms"),
        ("_px", "settings-page.unit-px"),
        ("_secs", "settings-page.unit-s"),
        ("_seconds", "settings-page.unit-s"),
        ("_s", "settings-page.unit-s"),
        ("_kb", "settings-page.unit-kb"),
        ("_mb", "settings-page.unit-mb"),
        ("_bytes", "settings-page.unit-bytes"),
        ("_lines", "settings-page.unit-lines"),
        ("_pt", "settings-page.unit-pt"),
        ("_hz", "settings-page.unit-hz"),
        ("_h", "settings-page.unit-h"),
        ("_bps", "settings-page.unit-bps"),
        ("_em", "settings-page.unit-em"),
    ];
    UNITS
        .iter()
        .find(|(suffix, _)| last.ends_with(suffix))
        .map(|(_, row)| *row)
}

/// The unit shown **after** a number field (*ms*, *px*, *lines*), in the window's
/// language, or `None` when the key's number has no unit.
pub fn unit_label(key: &str) -> Option<String> {
    unit_row(key).map(emuterra_session::i18n::translate)
}

/// Whether `key` holds a colour — drawn as a swatch and its hex, opened by the
/// picker, and validated by the colour grammar.
///
/// The answer is the **session inventory's**: the ten-name list and the
/// `ui.*_bg` pattern this function carried are gone, because the pattern swept
/// in keys no painter reads and a swatch on a key the window cannot spell is a
/// control that lies. The four keys the picker opened on without a reader got
/// their readers: each one is a per-element
/// background the chrome resolves and paints.
pub fn is_colour_key(key: &str) -> bool {
    emuterra_session::colour::is_colour_key(key)
}

/// The colour a row's swatch **shows** and the picker **starts** from: what the
/// window draws now, not the file's string.
///
/// ## The three readings, one function
///
/// * a **chrome role** key (`ui.accent` and the fifteen others that map onto a
///   theme role) — a value that differs from the schema default and reads as a
///   colour **is** the override the chrome draws; anything else draws the role,
///   and the role's colour is the one the chrome already resolved
///   ([`ChromeConfig::role_colour`]) — this is `config.rs`'s own rule, read
///   from the field the painter uses, never re-implemented here;
/// * a **palette override** (`terminal.foreground`, `terminal.background`,
///   `terminal.cursor_color`) — empty means the palette's own colour, read
///   from the palette the schema names (`themes::resolve_palette`), the same
///   fallback `ChromeConfig::build` and `RenderMetrics` follow;
/// * every other colour key (`terminal.selection_color`, the two search
///   colours, and the four the build does not read) — the value while it
///   reads, the schema's default otherwise.
///
/// The answer is always a lowercase `#rrggbb` string, because three readers
/// ask it — the chip, the accessible name and value, and the sheet's starting
/// colour — and three spellings of one colour are three chances to disagree.
pub fn effective_colour_hex(
    cfg: &ChromeConfig,
    settings: &Settings,
    key: &str,
    value: &str,
) -> String {
    use emuterra_session::colour::{hex_to_rgba, linear_to_srgb};
    use emuterra_session::themes::{PaletteSlot, Role};
    let from_rgba = |c: [f32; 4]| {
        format!(
            "#{:02x}{:02x}{:02x}",
            linear_to_srgb(c[0]),
            linear_to_srgb(c[1]),
            linear_to_srgb(c[2])
        )
    };
    let default = || spec_for(key).map(|spec| spec.default).unwrap_or("");
    let role = Role::ALL.into_iter().find(|r| r.legacy_key() == Some(key));
    let got = hex_to_rgba(value);
    if let Some(role) = role {
        // A chrome role: the override wins while it reads **and differs** from
        // the schema's default — `config.rs`'s rule, one reading — and a value
        // that equals the default (or does not read) is the role's own colour,
        // which is the field the chrome already resolved and draws.
        if let Some(read) = got {
            if value != default() {
                return from_rgba(read);
            }
        }
        if let Some(drawn) = cfg.role_colour(role) {
            return from_rgba(drawn);
        }
    } else if let Some(read) = got {
        // Not a role and readable: the value is its own drawn colour — the
        // search colours, the selection colour, a palette override that holds a
        // hex, and a dead key's sample.
        return from_rgba(read);
    }
    let slot = match key {
        "terminal.foreground" => Some(PaletteSlot::Fg),
        "terminal.background" => Some(PaletteSlot::Bg),
        "terminal.cursor_color" => Some(PaletteSlot::Cursor),
        _ => None,
    };
    if let Some(slot) = slot {
        let resolved =
            emuterra_session::themes::resolve_palette(settings.str_or_default("terminal.palette"));
        if let Some(rgba) = resolved.palette.rgba(slot) {
            return from_rgba(rgba);
        }
    }
    if let Some(d) = hex_to_rgba(default()) {
        return from_rgba(d);
    }
    // The last step is the theme's own deepest surface, never black: the same
    // chain `config.rs`'s role closure runs, and `themes::audit` is the test
    // that says a built-in default cannot reach it.
    from_rgba(cfg.surface_0)
}

/// What a colour key's **Reset** inherits from, and the one sentence that
/// names it on the button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColourInherit {
    /// A chrome role: the default is a hex the theme overrides.
    Theme,
    /// A palette override: the default **is** the empty string.
    Palette,
    /// A plain hex default: Reset writes the schema's own value.
    Schema,
}

/// The family `key`'s inherit belongs to — read from the tables that own it
/// (`themes::Role::legacy_key`, the schema's own default), not from a copy.
pub fn colour_inherits_from(key: &str) -> ColourInherit {
    use emuterra_session::themes::Role;
    if Role::ALL.iter().any(|role| role.legacy_key() == Some(key)) {
        return ColourInherit::Theme;
    }
    if spec_for(key).is_some_and(|spec| spec.default.is_empty()) {
        return ColourInherit::Palette;
    }
    ColourInherit::Schema
}

/// The Reset button's words: *what* it writes, named.
pub fn colour_inherit_label(key: &str) -> String {
    let id = match colour_inherits_from(key) {
        ColourInherit::Theme => "colour-picker.inherit-theme",
        ColourInherit::Palette => "colour-picker.inherit-palette",
        ColourInherit::Schema => "colour-picker.inherit-default",
    };
    emuterra_session::tr!(id)
}

/// The sheet's title — *goal + subject* : "Pick a
/// colour — Accent", the label the row shows.
pub fn colour_sheet_title(key: &str) -> String {
    tr!(
        "colour-picker.title",
        "label" => &crate::setting_labels::label_for(key)
    )
}

/// The Keyboard section's link to the Keybindings dialog.
pub fn keybindings_link_label() -> String {
    emuterra_session::tr!("settings-page.keybindings-link")
}

/// The **help disclosure**'s label: an arrow that says
/// which way the toggle goes, and the catalogue's word for the rows' help.
pub fn help_disclosure_label(_expanded: bool) -> String {
    // The **word** only: the arrow is an icon now, because the interface
    // font has no arrow glyph and drew an empty box before "Help".
    emuterra_session::tr!("settings-page.help-disclosure").to_string()
}

/// The disclosure's **chevron**: right while the help is closed, down while it
/// is open — the icon set's own chevrons, which the interface font cannot draw
/// as text.
pub fn help_disclosure_icon(expanded: bool) -> crate::icons::IconId {
    if expanded {
        crate::icons::IconId("disclosure_open")
    } else {
        crate::icons::IconId("disclosure_closed")
    }
}

/// The category list's bands.
#[derive(Debug, Clone, PartialEq)]
pub struct PageNav {
    /// The whole list: fixed width, one row per section.
    pub list: Band,
    /// One entry per section, in [`sections::SECTIONS`]' order. A row scrolled
    /// out of the list has an **empty** band (no paint, no hit).
    pub items: Vec<PageNavItem>,
    /// How many whole rows the list shows.
    pub visible: usize,
    /// The applied scroll: the first shown row, clamped to `0..=max_scroll`.
    pub scroll: usize,
    /// The furthest the list may scroll, in rows; `0` when every row fits.
    pub max_scroll: usize,
    /// The list's scrollbar track (empty when every row fits).
    pub scrollbar: Band,
    /// The thumb inside the track, or `None` when nothing scrolls.
    pub thumb: Option<Band>,
    /// Whether the menu shows **icons only** — the names are hidden because
    /// the page is narrow.
    pub icons_only: bool,
}

impl PageNav {
    /// The scroll that keeps category `index` in the list, or `None` when it
    /// already is.
    pub fn scroll_to_show(&self, index: usize) -> Option<usize> {
        if index < self.scroll {
            return Some(index);
        }
        let visible = self.visible.max(1);
        if index + 1 > self.scroll + visible {
            return Some(index + 1 - visible);
        }
        None
    }

    /// The scroll the pointer at `y` on the track asks for (thumb drag).
    pub fn scroll_for_y(&self, y: f32, min_thumb: f32) -> usize {
        page_scroll_at_rail_y(
            self.items.len(),
            self.visible,
            self.max_scroll,
            y - self.scrollbar.y,
            self.scrollbar.h,
            min_thumb,
        )
    }
}

/// One row of the category list.
#[derive(Debug, Clone, PartialEq)]
pub struct PageNavItem {
    /// The section's place in [`sections::SECTIONS`] — the model's own numbering.
    pub index: usize,
    /// The whole row, for the hover, the selection and the hit.
    pub band: Band,
    /// The accent bar at the row's left edge (drawn only on the selected row).
    ///
    /// **three** pixels wide, **inside** the row's plate, and inset two pixels
    /// from the row's top and bottom — a bar that reaches the row's own edges
    /// reads as a border, and a border is what the old selected state was.
    pub accent: Band,
    /// The icon's square.
    pub icon: Band,
    /// The name's place, from the icon to the row's right edge.
    pub title: Band,
    /// Whether this is the selected section.
    pub active: bool,
}
