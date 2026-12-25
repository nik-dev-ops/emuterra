use super::*;

/// What the search bar carries, borrowed from the application.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SearchBar<'a> {
    /// What has been typed, which is also what the search matched on.
    pub needle: &'a str,
    /// The **caret** in the needle — the **character** index it sits at.
    ///
    /// The bar drew its caret *after the last shown character* before, which
    /// is a caret that never follows the pointer: a person who clicked in the
    /// middle of their own pattern saw the bar disagree with them. The caret
    /// is the **field's** caret, and the field's caret is what a click moves.
    pub caret: usize,
    /// Whether the pattern was a **regular expression** (`ui.search_regex`).
    ///
    /// The bar shows it, because a person who searched for `1.2` and got something
    /// else has to be able to see that the pattern was a regular expression.
    pub regex: bool,
    /// Whether the search was **case sensitive** (`ui.search_case_sensitive`).
    pub case_sensitive: bool,
    /// `(n, m)` — which match the view is on, and how many there are.
    pub count: Option<(usize, usize)>,
    /// Where the other matches are on the scrollbar track.
    pub ticks: &'a [SearchTick],
    /// The current match's row, as a band over the terminal, or `None` when it is off
    /// screen or there is no current match.
    pub highlight: Option<Band>,
}

// ---------------------------------------------------------------------------
// The scrollback search: the field over the grid, and what a match looks like
// ---------------------------------------------------------------------------

/// The scrollback search's field, drawn over the grid's **top** row.
///
/// ## Why over the grid and not in the chrome
///
/// Putting it in the chrome instead would move the grid's origin for one frame — the grid's rect
/// is the single source of its size, its origin and where the chrome may draw — so a search bar
/// that appears and disappears would resize the terminal under the person reading it.
///
/// ## What is drawn, and in what order
///
/// Three things, in this order, and the order is the design:
///
/// 1. **The current match's marker**, at the left edge of its row. An `accent` bar, the same
///    [`selection_bar_px`] the open side tab and the selected tree row use — one rule for "this is
///    the one you are on", drawn three times.
/// 2. **The match marks** on the scrollbar track, so a person can see where the other
///    matches are before pressing `Enter` twice.
/// 3. **The strip**: a `surface_1` plate carrying the `search` icon, the needle in a
///    field of its own with a caret, the two mode chips, the `n of m` count, and
///    Previous / Next / Close at its right-hand end.
///
/// The strip is last so it is over everything — and the application keeps the current
/// match below it ([`crate::TerminalApp::scroll_to_match`]), because a strip that
/// covered the line it just found would be a search that hides its own answer.
pub fn paint_search(
    m: &Measurer,
    c: &mut Chrome,
    l: &Layout,
    cfg: &ChromeConfig,
    state: &ChromeState<'_>,
    icons: crate::icons::IconResolver<'_>,
) {
    let Some(search) = state.search else { return };

    // --- 1. the marker on the current match's row -------------------------------
    if let Some(band) = search.highlight {
        let w = selection_bar_px(cfg).min(band.w);
        if w > 0.0 && band.h > 0.0 {
            c.rects
                .push(Rect::solid(band.x, band.y, w, band.h, cfg.accent));
        }
    }

    // --- 2. the marks on the scrollbar track ------------------------------------
    // Drawn **only when the track is**, because a mark on a bar nobody can see is a
    // mark for nobody: `terminal.scrollbar = "never"` is a person saying the bar is not
    // part of their window.
    if state.scrollbar.visible {
        let track = scrollbar_track_in(active_pane_band(state, l), cfg);
        // The same 2 px accent bar as the marker above, and the same rule: it is the
        // window's one "this is the one you are on" measure. `.min(track.h)` so a track
        // shorter than the bar gets a bar rather than one drawn above its own top edge.
        let h = selection_bar_px(cfg).min(track.h);
        if h > 0.0 {
            for (y, current) in search_ticks(search.ticks, track.h) {
                c.rects.push(Rect::solid(
                    track.x,
                    (track.y + y).min(track.y + track.h - h),
                    track.w,
                    h,
                    if current { cfg.accent } else { cfg.text_muted },
                ));
            }
        }
    }

    // --- 3. the bar -------------------------------------------------------------
    // The count **and** the scope: one string, so the bar's width is measured from
    // what is drawn.
    let count = search_bar_text(search.count, cfg.search_max_rows);
    let Some(bar) = search_bar(l, cfg, m, search.needle, count.as_deref()) else {
        return;
    };
    plate(
        c,
        &bar,
        &crate::look::Look {
            fill: Some(cfg.surface_1),
            border: Some(cfg.border),
            text: cfg.text_primary,
            edge: crate::look::Edge::None,
        },
        cfg,
    );
    let inner = search_inner(bar);
    if inner.is_empty() {
        return;
    }
    // The slots come from one function, the one the strip's width and the hit map use.
    let slots = search_slots(inner, cfg, m, count.as_deref());
    let icon_edge = slots.icon_edge;
    let text_x = slots.text_x;
    let field_w = slots.field_w;
    let y = text_y(&inner, m);
    // The field's **box**, drawn first: the icon, the pattern and the caret all sit
    // inside it, and a plate drawn over them would be a field with a sticker on it.
    plate(
        c,
        &slots.field,
        &crate::look::Look {
            fill: Some(cfg.sunken),
            border: Some(cfg.border),
            text: cfg.text_primary,
            edge: crate::look::Edge::Sunken,
        },
        cfg,
    );
    icon_quad(
        c,
        icons,
        crate::icons::IconId("search"),
        inner.x,
        inner.y + (inner.h - icon_edge) * 0.5,
        icon_edge,
    );

    // The needle, in its **window**, with a caret — a search field with no caret
    // is a label a person cannot tell they can edit.
    //
    // The caret is the **field's** caret: its `x` is the width of the shown text
    // **before** it, in the unit the text is drawn in. It used to be drawn after
    // the last shown character, which is a caret that never follows the pointer.
    //
    // And the shown text is the run **around the caret**, not the pattern's head:
    // a long pattern drawn as a head left the caret clamped at the end of the
    // head, on the ellipsis, while the character it edits was off the bar — and
    // the click resolved against the whole pattern from the field's left edge, so
    // it landed on a different character than the one under the pointer.
    let window = needle_window(m, search.needle, search.caret, field_w);
    c.labels.push(Label {
        x: text_x,
        y,
        text: window.drawn.clone(),
        color: cfg.text_primary,
        face: FaceId::UI,
        px: m.px,
    });
    let before: String = window
        .text
        .chars()
        .take(search.caret.saturating_sub(window.start))
        .collect();
    let caret_x = window.text_x(text_x, &|t| m.width(t)) + m.width(&before);
    if caret_x < text_x + field_w {
        // The caret is **on the text's line** — the modal input's rule, and the
        // reason it is here and not inlined.
        fill(c, &field_caret_band(inner, caret_x, m), cfg.text_primary);
    }

    // The two mode chips, **after** the needle: `.*` says the pattern is a regular
    // expression and `Aa` says the search is case sensitive. Both are always drawn, and
    // the one that is **on** wears a plate *and* the accent colour.
    paint_switch(
        c,
        cfg,
        m,
        crate::look::interaction_of(&Hit::SearchRegex, state, true),
        &slots.regex,
        SEARCH_REGEX_LABEL,
        search.regex,
    );
    paint_switch(
        c,
        cfg,
        m,
        crate::look::interaction_of(&Hit::SearchCase, state, true),
        &slots.case,
        SEARCH_CASE_LABEL,
        search.case_sensitive,
    );

    // The three buttons at the strip's right-hand end — the report's other half: the
    // matches could only be walked with the keyboard, and the strip could only be
    // ended with the keyboard.
    let marks = search_marks(m);
    paint_button(
        c,
        cfg,
        m,
        crate::look::interaction_of(&Hit::SearchPrev, state, true),
        &slots.prev,
        marks.prev,
    );
    paint_button(
        c,
        cfg,
        m,
        crate::look::interaction_of(&Hit::SearchNext, state, true),
        &slots.next,
        marks.next,
    );
    paint_button(
        c,
        cfg,
        m,
        crate::look::interaction_of(&Hit::SearchClose, state, true),
        &slots.close,
        marks.close,
    );
    if let (Some(text), Some(x)) = (count, slots.count_x) {
        c.labels.push(Label {
            x,
            y,
            text,
            // `text_muted`, not `text_primary`: the count is a status, and the needle is
            // the thing being edited.
            color: cfg.text_muted,
            face: FaceId::UI,
            px: m.px,
        });
    }
}

/// One mode chip: its plate and its mark.
///
/// **On** is [`crate::look::Interaction::Pressed`]'s own picture — the control pushed
/// into the bar it stands in — because that is what a switch that is on *is*, and the
/// picture is a fill, a border and a reversed bevel rather than a colour.
///
/// The label keeps the accent colour it had, so the state is carried twice: a shape and
/// a colour. **Off** is the strip's own plate with a muted mark.
fn paint_switch(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    m: &Measurer,
    i: crate::look::Interaction,
    band: &Band,
    mark: &str,
    on: bool,
) {
    let look = strip_look(
        if on {
            crate::look::Interaction::Pressed
        } else {
            i
        },
        cfg,
    );
    plate(c, band, &look, cfg);
    c.labels.push(Label {
        x: band.x + SEARCH_CHIP_PAD,
        y: text_y(band, m),
        text: mark.to_string(),
        color: if on { cfg.accent } else { cfg.text_muted },
        face: FaceId::UI,
        px: m.px,
    });
}

/// The strip's answer to "what does one of its six slots look like": the control's
/// own table, with the **fill** the table leaves out at rest.
///
/// ## Why the fill is added here
///
/// So every slot of the strip — the field, the two chips, the three buttons — is a
/// plate: `surface_2` at rest, the bar's own step, and `sunken` when it is pressed or
/// switched on.
fn strip_look(i: crate::look::Interaction, cfg: &ChromeConfig) -> crate::look::Look {
    let base = crate::look::control_for(i, cfg);
    crate::look::Look {
        fill: Some(base.fill.unwrap_or(cfg.surface_2)),
        border: Some(base.border.unwrap_or(cfg.border)),
        ..base
    }
}

/// One of the strip's buttons: its plate and its mark, the plate the pointer's own
/// answer.
fn paint_button(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    m: &Measurer,
    i: crate::look::Interaction,
    band: &Band,
    mark: &str,
) {
    plate(c, band, &strip_look(i, cfg), cfg);
    // The mark is **centred**: the three of them are one wide, so a row of buttons whose
    // marks were left-aligned would be a row with a ragged middle.
    let text_w = m.width(mark);
    c.labels.push(Label {
        x: (band.x + (band.w - text_w) * 0.5).max(band.x),
        y: text_y(band, m),
        text: mark.to_string(),
        color: if i == crate::look::Interaction::Disabled {
            cfg.text_muted
        } else {
            cfg.text_primary
        },
        face: FaceId::UI,
        px: m.px,
    });
}

/// What the pointer is told when it rests on one of the strip's three buttons.
///
/// **The key is said**, because the button is the pointer's door onto the key.
/// A tooltip that named the button and not its key would leave the key to be
/// discovered anyway.
///
/// The keys are the **field's own**, and they are the keys the window answers:
/// `Enter` is the older match, `Shift+Enter` the newer one and `Esc` the close
/// ([`crate::app::search_key`]). They are in the catalogue and not pasted here,
/// so the sentence a person reads is the sentence both languages hold.
pub fn search_control_tooltip(hit: &Hit) -> Option<String> {
    let key = match *hit {
        Hit::SearchPrev => "search.tip-prev",
        Hit::SearchNext => "search.tip-next",
        Hit::SearchClose => "search.tip-close",
        _ => return None,
    };
    Some(emuterra_session::tr!(key))
}

/// The `n of m` a search found — `1 of 12`, or `no match`.
///
/// **Three states and not two**, for the reason [`bottom_bar_texts`]'s `history` is an
/// `Option`: a search that has found nothing and a search that has not run are different
/// facts, and a bar that printed `0 of 0` for the first would be telling a person their
/// scrollback has no lines in it.
pub fn search_count_text((n, m): (usize, usize)) -> String {
    if m == 0 {
        emuterra_session::tr!("search.count-no-match")
    } else {
        let n = n.to_string();
        let m = m.to_string();
        emuterra_session::tr!("search.count-of", "n" => &n, "m" => &m)
    }
}

/// The **scope** of the search — how much of the history it reads.
///
/// `None` when the bound is **not** finite (`ui.search_max_rows = 0` reads the
/// whole scrollback, and a scope that says "the newest 0 rows" would be a lie).
///
/// ## Why the bar says it
///
/// A search that found nothing reads as "there is no such line", and a person who
/// set the bound sees "no match" for a line that is **older** than the bound. The
/// bar therefore names the rows it read: `Newest 500 rows`.
pub fn search_scope_text(cap: usize) -> Option<String> {
    if cap == 0 {
        return None;
    }
    let rows = cap.to_string();
    Some(emuterra_session::tr!("search.scope-newest", "rows" => &rows))
}

/// The bar's **right-hand** text: the count of the matches **and** the scope of
/// the search, as one string.
///
/// ## Why one string and not two labels
///
/// The bar has one slot for the text on its right, and the painter, the hit map
/// and the pointer all measure **the string that is drawn** — two strings would
/// be two widths, and the second one would be measured by one of the three and
/// not by the others.
pub fn search_bar_text(count: Option<(usize, usize)>, cap: usize) -> Option<String> {
    let count = count.map(search_count_text);
    let scope = search_scope_text(cap);
    match (count, scope) {
        (None, None) => None,
        (Some(count), None) => Some(count),
        (None, Some(scope)) => Some(scope),
        (Some(count), Some(scope)) => Some(format!("{count} · {scope}")),
    }
}

/// The label of the **regular expression** switch (`ui.search_regex`).
pub const SEARCH_REGEX_LABEL: &str = ".*";

/// The label of the **case sensitive** switch (`ui.search_case_sensitive`).
pub const SEARCH_CASE_LABEL: &str = "Aa";

/// The room the two switches take in the bar.
///
/// The room the two mode chips take in the strip: both of them, gap for gap.
///
/// **Both of them are always drawn**, and the one that is on wears a plate: a
/// person has to be able to see what the search is doing without opening the
/// settings.
pub fn search_switches_width(m: &Measurer) -> f32 {
    search_chip_width(m) * 2.0 + SEARCH_CHIP_GAP
}

/// One mode chip: its mark and the air on both sides of it.
///
/// **One width for both chips**, the widest mark's, so the strip's right-hand end
/// does not move when a switch is turned over and `.*` is not a wider box than `Aa`.
pub fn search_chip_width(m: &Measurer) -> f32 {
    m.width(SEARCH_REGEX_LABEL).max(m.width(SEARCH_CASE_LABEL)) + SEARCH_CHIP_PAD * 2.0
}

/// The air inside a mode chip, and the gap between the two of them and between
/// the strip's buttons.
const SEARCH_CHIP_PAD: f32 = 4.0;
const SEARCH_CHIP_GAP: f32 = 4.0;

/// How many characters of the pattern the field keeps room for.
///
/// **A count of characters and not a pixel number**, because the room a field is
/// worth is a room in the face it draws in: twelve characters of the UI face is
/// twelve characters of pattern, whatever the person's font size.
pub const SEARCH_FIELD_MIN_CHARS: usize = 12;

/// How many characters the field keeps when the pane cannot pay for the minimum.
pub const SEARCH_FIELD_FLOOR_CHARS: usize = 2;

/// The room a field of `chars` characters keeps.
pub fn search_field_width(m: &Measurer, chars: usize) -> f32 {
    m.width("m") * chars as f32
}

/// The three marks the strip's buttons are drawn with.
///
/// `↑` is `Previous` and `↓` is `Next` — the direction **in the list the strip
/// counts** (`1 of 12`), which is the reading [`crate::TerminalApp::search_position`]
/// gives and the tooltips say out loud. A face without the arrows gets `<` and `>`
/// for the reason [`crate::chrome::select_arrows`] gives: a `.notdef` box where an
/// arrow should be is a picture that says nothing.
pub fn search_marks(m: &Measurer) -> SearchMarks {
    SearchMarks {
        prev: if m.has_glyph('\u{2191}') {
            "\u{2191}"
        } else {
            "<"
        },
        next: if m.has_glyph('\u{2193}') {
            "\u{2193}"
        } else {
            ">"
        },
        close: if m.has_glyph('\u{00d7}') {
            "\u{00d7}"
        } else {
            "x"
        },
    }
}

/// The strip's three button marks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SearchMarks {
    /// `Previous`: the match before this one in the list — the **newer** line, and
    /// what `Shift+Enter` does.
    pub prev: &'static str,
    /// `Next`: the match after this one — the **older** line, and what `Enter` does.
    pub next: &'static str,
    /// `Close`: what `Esc` does.
    pub close: &'static str,
}

/// The room one of the strip's buttons takes: the widest mark, with the chip's
/// air on both sides.
///
/// One width for the three of them, for the reason the chips are one width.
pub fn search_button_width(m: &Measurer) -> f32 {
    let marks = search_marks(m);
    m.width(marks.prev)
        .max(m.width(marks.next))
        .max(m.width(marks.close))
        + SEARCH_CHIP_PAD * 2.0
}

/// The room the three buttons take, gap for gap.
pub fn search_buttons_width(m: &Measurer) -> f32 {
    search_button_width(m) * 3.0 + SEARCH_CHIP_GAP * 2.0
}

/// Everything in the strip's inside that is **not** the needle's field: the icon,
/// the air on both sides of the field, the two chips, the count and the gap
/// before it, and the three buttons.
///
/// **The same sum `search_slots` lays out**, term for term, because the strip's
/// width is cut from it: a fixed width that is not the layout is how the count
/// came to overlap the case switch.
pub(super) fn search_fixed_width(cfg: &ChromeConfig, m: &Measurer, count: Option<&str>) -> f32 {
    let count_w = count.map_or(0.0, |t| SEARCH_CHIP_GAP + m.width(t));
    cfg.small_icon_px
        + QUICK_PAD * 2.0
        + search_switches_width(m)
        + SEARCH_CHIP_GAP
        + count_w
        + search_buttons_width(m)
}

/// The needle's **window**: the run of the pattern that is on the bar.
///
/// [`crate::path_field::Window`] with the bar's own room and the field's own air,
/// in one function, because the **painter** and the **click** have to cut the same
/// window: a caret drawn in one window and edited in another is the same
/// disagreement the modal's fields had. The air is half the bar's quick-field pad
/// — the same number the bar lays its slots out with.
pub fn needle_window(
    m: &Measurer<'_>,
    needle: &str,
    caret: usize,
    field_w: f32,
) -> crate::path_field::Window {
    crate::path_field::Window::of(needle, caret, field_w, QUICK_PAD * 0.5, m)
}

/// Where the parts of the search strip stand, in window pixels.
///
/// **One function** for the painter, the hit map and the strip's width, so a
/// switch is never drawn in one place and pressed in another.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SearchSlots {
    /// The icon's edge.
    pub icon_edge: f32,
    /// Where the needle starts.
    pub text_x: f32,
    /// How wide the needle's field is.
    pub field_w: f32,
    /// The field's **box**: the sunken rectangle the pattern is typed into.
    ///
    /// It is the field's room plus the air on both sides of it, and it is drawn
    /// **before** the needle so the plate and the mark cannot disagree about where
    /// the editable part of the strip is.
    pub field: Band,
    /// Where the `.*` mark is drawn — its chip is `regex`.
    pub regex_x: f32,
    /// Where the `Aa` mark is drawn — its chip is `case`.
    pub case_x: f32,
    /// The `.*` chip: where it is drawn, and where it is pressed.
    pub regex: Band,
    /// The `Aa` chip.
    pub case: Band,
    /// Where the count starts (it is right-aligned), when there is room for one.
    ///
    /// `None` is the narrow pane's answer: the count is the strip's **status**,
    /// and a strip that cannot show the status and its buttons shows its buttons.
    pub count_x: Option<f32>,
    /// The `Previous` button.
    pub prev: Band,
    /// The `Next` button.
    pub next: Band,
    /// The `Close` button.
    pub close: Band,
}

/// Lays the strip's inside out: icon, needle, the two chips, the count, and the
/// three buttons — each with its own space, in that order.
pub fn search_slots(
    inner: Band,
    cfg: &ChromeConfig,
    m: &Measurer,
    count: Option<&str>,
) -> SearchSlots {
    let icon_edge = cfg.small_icon_px.min(inner.h);
    let text_x = inner.x + icon_edge + QUICK_PAD;
    let right = inner.x + inner.w;

    // The three buttons are laid out **from the right edge inwards**, so they are
    // the last thing a narrow pane takes away — and the first thing a person aims
    // at.
    let bw = search_button_width(m);
    let close = Band::at(right - bw, inner.y, bw, inner.h);
    let next = Band::at(close.x - SEARCH_CHIP_GAP - bw, inner.y, bw, inner.h);
    let prev = Band::at(next.x - SEARCH_CHIP_GAP - bw, inner.y, bw, inner.h);
    let nav_left = prev.x;

    // The count sits to the left of the buttons — and only when the strip still
    // keeps a field of at least the floor beside it. The question is asked of
    // `search_fixed_width`, the same sum the strip's own width is cut with, so the
    // plate and its slots cannot disagree about whether the count fits.
    let count_w = count.map(|t| m.width(t));
    let field_if_count = inner.w - search_fixed_width(cfg, m, count);
    let show_count =
        count_w.is_some() && field_if_count >= search_field_width(m, SEARCH_FIELD_FLOOR_CHARS);
    let (count_x, switches_right) = match (show_count, count_w) {
        (true, Some(w)) => {
            let x = nav_left - SEARCH_CHIP_GAP - w;
            (Some(x), x - SEARCH_CHIP_GAP)
        }
        _ => (None, nav_left - SEARCH_CHIP_GAP),
    };

    let chip = search_chip_width(m);
    let case = Band::at(switches_right - chip, inner.y, chip, inner.h);
    let regex = Band::at(case.x - SEARCH_CHIP_GAP - chip, inner.y, chip, inner.h);
    let field_w = (regex.x - QUICK_PAD - text_x).max(0.0);
    // The box is the field plus the air on both sides of it, and it is inset a
    // hair from the strip's own plate so the two seams are not one line.
    let field = Band::at(
        (text_x - SEARCH_CHIP_PAD * 0.5).max(inner.x),
        inner.y + 1.0,
        (field_w + SEARCH_CHIP_PAD).min(inner.w.max(0.0)),
        (inner.h - 2.0).max(0.0),
    );
    SearchSlots {
        icon_edge,
        text_x,
        field_w,
        field,
        regex_x: regex.x + SEARCH_CHIP_PAD,
        case_x: case.x + SEARCH_CHIP_PAD,
        regex,
        case,
        count_x,
        prev,
        next,
        close,
    }
}

/// The strip's band — over the **top** of the terminal band, at its right-hand
/// end — or `None` when there is nothing to draw or no room to draw it in.
///
///
/// ## `count` is `Option<&str>` and not `Option<(usize, usize)>`
///
/// So the width is measured from **the string that is drawn**, once, and the count text
/// and the measured width cannot come from two places.
///
/// ## Why `needle` is `_needle`
///
/// **Because the strip's width is no longer read from it.** The parameter stays because the width
/// **is** read from the pane, and the pane is not in the needle's place: a caller that hands the
/// pattern here hands the same pattern to the painter and to the pointer, and the two cannot
/// disagree about what is drawn.
pub fn search_bar(
    l: &Layout,
    cfg: &ChromeConfig,
    m: &Measurer,
    _needle: &str,
    count: Option<&str>,
) -> Option<Band> {
    let pad = QUICK_PAD;
    let h = (m.line_height() + pad * 2.0).max(0.0);
    // Over the terminal's own padding, so the bar covers the margin L2 put there before
    // it covers a single cell of text.
    let inset = cfg.terminal_padding.max(0.0);
    // The width is the sum of the **slots** `search_slots` lays out, gap for gap, so the
    // strip is exactly as wide as what is drawn in it (or the count would overlap
    // the case switch). The needle's field is
    // measured **once**, at the strip's own minimum, and a pane narrower than that
    // **narrows the field** — the chips and the buttons do not move.
    let avail = (l.terminal.w - inset * 2.0).max(0.0);
    let min = search_field_width(m, SEARCH_FIELD_MIN_CHARS);
    let floor = search_field_width(m, SEARCH_FIELD_FLOOR_CHARS);
    let with_count = search_fixed_width(cfg, m, count);
    let bare = search_fixed_width(cfg, m, None);
    // A pane that cannot pay for the count **and** a field of the floor loses the
    // count, which is the strip's status and not one of its controls.
    let fixed = if avail - pad * 2.0 - with_count >= floor {
        with_count
    } else {
        bare
    };
    let field = (avail - pad * 2.0 - fixed).clamp(floor, min);
    let w = (pad * 2.0 + fixed + field).min(avail);
    let x = l.terminal.x + l.terminal.w - w - inset;
    let y = l.terminal.y + inset;
    if l.terminal.is_empty() || w <= 0.0 || h <= 0.0 {
        return None;
    }
    // **Clamped into the band**: a window narrower than the bar must not draw a bar that
    // runs off its own surface (the reason `layout`'s `clip` closure exists).
    if x < l.terminal.x {
        return None;
    }
    let top = y.min(l.terminal.y + l.terminal.h);
    Some(Band::at(
        x,
        top,
        w,
        h.min(l.terminal.y + l.terminal.h - top),
    ))
}

/// How many rows of the grid a strip band covers, given the grid's own cell
/// height.
/// **One function**, because the painter covers the rows and the application is
/// the thing that must not **scroll a match into** them
/// ([`crate::TerminalApp::scroll_to_match`]): a number computed twice is how the
/// search ends up highlighting a row its own strip is standing on.
pub fn search_covered_rows(bar: Option<Band>, terminal: Band, cell_h: f32) -> usize {
    let Some(bar) = bar else {
        return 0;
    };
    if cell_h <= 0.0 || bar.is_empty() || terminal.is_empty() {
        return 0;
    }
    let covered = (bar.y + bar.h - terminal.y).max(0.0);
    (covered / cell_h).ceil() as usize
}

/// One search mark on the scrollback track: where along it, and whether it is the match
/// the view is on.
///
/// **A fraction of the track and not a row number**, because the painter has the track
/// and the application has the grid, and passing rows to the painter would make it do the
/// grid's arithmetic — the second copy of a decision this file exists to prevent.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SearchTick {
    /// `0.0` is the live bottom and `1.0` the oldest line of the history.
    pub frac: f32,
    /// Whether this is the match the view is on.
    pub current: bool,
}

/// The marks as `(y, current)` **in whole pixels**, at most one per pixel row.
///
/// ## Why one per pixel
///
/// Because the track is tens or hundreds of pixels tall and the search may have found
/// hundreds of matches: fifty matches inside one pixel are one mark, and drawing fifty
/// overlapping rectangles for them costs a frame's time to say something one rectangle
/// already said. `ui.search_max_rows` bounds the list; this bounds the drawing.
///
/// A row that carries the **current** match keeps it, whichever order the two arrived
/// in — the marker on the track is how a person finds the match they are on when they
/// have scrolled away from it, and losing that to a deduplication would make the current
/// mark indistinguishable from the other ninety-nine.
pub fn search_ticks(ticks: &[SearchTick], track_h: f32) -> Vec<(f32, bool)> {
    if track_h <= 0.0 || ticks.is_empty() {
        return Vec::new();
    }
    let pixels = (track_h.ceil() as usize).max(1);
    let mut on = vec![false; pixels];
    let mut current = vec![false; pixels];
    for t in ticks {
        // `.clamp(..)` at both ends rather than a modulo: a `frac` outside `0.0..=1.0`
        // is a caller that computed it wrong, and folding it into the track is a
        // quieter answer than skipping the mark.
        let row = ((t.frac * track_h).round() as isize).clamp(0, pixels as isize - 1) as usize;
        on[row] = true;
        current[row] |= t.current;
    }
    (0..pixels)
        .filter(|&r| on[r])
        .map(|r| (r as f32, current[r]))
        .collect()
}
