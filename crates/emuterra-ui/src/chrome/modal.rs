use super::*;

/// How a panel is framed: inside the terminal band as a **sheet** (a scrim, a
/// plate, a title bar with a close and a drag handle), or as the **body of a
/// window** the OS frames: no scrim, no plate border, no in-panel close,
/// drag bar or title bar, and the panel is exactly the window's client band.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum PanelFrame {
    /// The in-window sheet (today's look, and the fallback on Wayland).
    #[default]
    Sheet,
    /// The body of a dialog window; `client` is the window's client band.
    Window {
        /// The client area of the window, in the window's own pixels.
        client: Band,
    },
}

impl PanelFrame {
    /// The client band of a window frame.
    pub fn client(self) -> Option<Band> {
        match self {
            PanelFrame::Sheet => None,
            PanelFrame::Window { client } => Some(client),
        }
    }
}

/// What the panel carries, borrowed from the application.
///
/// `scroll` is here and not in `chrome::paint` because the painter does not own the
/// panel: the wheel moves it, `Esc` closes it, and a painter that kept the offset would
/// be a second owner of the position a reader is in.
#[derive(Debug, Clone, PartialEq)]
pub struct ModalPanel<'a> {
    pub title: &'a str,
    pub rows: &'a [crate::modal::ModalRow],
    /// Whether explanatory popup rows are visible for this popup kind.
    pub help_visible: bool,
    /// The first row drawn — the window's scroll offset, clamped by the window.
    pub scroll: usize,
    /// Where the panel's **top-left corner** is, or `None` for centred.
    ///
    /// ## Why the position is beside the panel and not in [`crate::modal::Modal`]
    ///
    /// Because `Modal` is the panel's **contents** — `Eq`, with a keyboard contract
    /// and no floats — and a position is geometry. It is also the window's own fact:
    /// a drag moves it, a resize re-clamps it, and every open throws it away. The
    /// `None` is the whole of "opens centred": it is the state a fresh panel is in
    /// and the state [`crate::app::TerminalApp::open_modal`] leaves behind.
    ///
    /// **It is never persisted.** There is no settings key for it and nothing in
    /// this module writes a file.
    pub origin: Option<(f32, f32)>,
    /// The icon beside the title (`help`, `packages`), because the two panels are opened
    /// by two buttons that carry one each and a title without it is the only place in the
    /// window where the button's icon does not follow it.
    pub icon: crate::icons::IconId,
    /// The **open list** of a `Select` row, when one is open.
    ///
    /// The list is the window's **one** list ([`crate::chrome::Dropdown`]) and
    /// the panel's own state of it — the same list the Settings page's
    /// choices open.
    pub select_popup: Option<&'a crate::modal::SelectPopup>,
    /// Which row has the keyboard, so the painter can draw an input row's `accent` edge
    /// and its caret.
    ///
    /// `None` when the focused row is not one (a heading, or a read-only panel with no
    /// focusable row at all), and `None` is **also** the answer for every panel whose rows
    /// cannot take a caret — the two read the same because the painter's job is the same:
    /// draw an edge only where the keyboard is.
    pub focus: Option<usize>,
    /// Whether the keyboard is on the panel's close control: it gets the focus ring.
    pub close_focused: bool,
}

// The panel over the window
// ---------------------------------------------------------------------------

/// A panel's rectangle and how many of its rows fit inside it.
///
/// **One function and not two**, because the second is arithmetic on the first: the
/// painter draws the rows a caller asked about and the window clamps its scroll against
/// the same number, and two functions that each re-derived "how many rows are on screen"
/// would be the pair that disagrees the first time a panel's title wrapped.
///
/// ## A row is not always one line
///
/// A **list row** draws one item per line, so the panel's rows are counted in **lines**
/// and not in rows. `row_lines` says how tall each row is and `page_lines` how many
/// lines the page uses — and both are needed, because the rows after a list have to be
/// drawn **under** it and not over it.
#[derive(Debug, Clone, PartialEq)]
pub struct PanelGeometry {
    pub band: Band,
    /// The title row and the air between its rule and the first body row.
    pub title_body_h: f32,
    /// The height the **whole** body and foot ask for at this width, on the
    /// grid, before a fixed client or a room cap holds the panel to less.
    pub natural_h: f32,
    /// How many rows the panel shows, from `scroll`.
    pub visible: usize,
    /// How many **lines** each row of the panel occupies, in the panel's own order.
    ///
    /// The whole panel and not the page, because a row's height is a property of the
    /// row and the painter needs the heights of the rows **above** the one it draws.
    pub row_lines: Vec<usize>,
    /// Exact pixel heights for rows whose density does not follow the body line grid.
    pub row_heights: Vec<f32>,
    /// Gaps after each row, including the larger gap before a group heading.
    pub row_gaps: Vec<f32>,
    /// Which rows are the **trailing** button rows - the ones that share the
    /// row above them.
    pub trailing_rows: Vec<bool>,
    /// The rows the geometry measured - the row band reads them for the
    /// trailing buttons' own words.
    pub rows: Vec<crate::modal::ModalRow>,
    /// Whether host-picker checkboxes use two columns at this panel width.
    pub two_column_choices: bool,
    /// Which row indices occupy the right side of a two-column choice row.
    pub right_column_rows: Vec<bool>,
    /// Which row indices are host-picker choice columns.
    pub choice_column_rows: Vec<bool>,
    /// The column of each choice row inside its line: `0` for the first (or a
    /// row of its own), `1`, `2`... for the rows that share the line above it.
    pub column_slots: Vec<usize>,
    /// How many columns the widest line of choices has (`2` for the host
    /// picker, `3` for the permission grid).
    pub choice_columns: usize,
    /// The first row that is drawn — the window's scroll offset, clamped.
    pub scroll: usize,
    /// How many **lines** the page uses — the lines of the rows that fit.
    pub page_lines: usize,
    /// The **pinned footer**: `(first row, lines)` of the rows after a
    /// [`crate::modal::ModalRow::Pin`] marker. They are drawn at the panel's
    /// bottom whatever the scroll, and are not counted in `visible`.
    pub pinned: Option<(usize, usize)>,
    /// The panel's **foot** — the index of its last row of buttons, when it has
    /// one.
    ///
    /// The foot is **not** part of the scrolling body: it stands at the panel's
    /// bottom, under a rule of its own, with its own padding. The row band and
    /// the painter both read it here, so the foot is in the same place in both.
    pub foot: Option<usize>,
    /// The **foot's own height** in pixels — the lines of buttons it holds and
    /// the eight pixels between them, **plus** the note's own line when the
    /// note needs one.
    ///
    /// The foot's row is counted in **lines** like every other row, and a line
    /// is the body's unit — but a foot that **wraps** onto a second line of
    /// buttons needs the two lines and the gap between them, which is more
    /// than a whole number of lines. So the foot's height is carried in
    /// **pixels** here, and the row band and the painter both read it.
    pub foot_h: f32,
    /// The foot's **buttons' own height** in pixels — the lines of buttons and
    /// the eight pixels between them, without the note's line.
    ///
    /// The buttons stand in the **lower** part of the foot's band, and this is
    /// how much of it is theirs: the note's line — when it has one — stands
    /// above them.
    pub foot_buttons_h: f32,
    /// The panel's **note** — the `rows 12–27 of 34` line — when the panel's
    /// body does **not** fit.
    ///
    /// The note is a **fact of the panel** and not of the painter: the geometry
    /// decides whether there is one and where it stands, and the painter draws
    /// it. The two cannot disagree about whether the panel says where it is.
    ///
    /// It is **`None`** when the body fits — a panel that fits says nothing and
    /// reserves nothing.
    pub foot_note: Option<String>,
    /// The **note's band** — where the note is drawn — when there is a note.
    ///
    /// The note stands in the **foot**: on the **left**, on the foot's **first
    /// line**, or on a line of its own **above** the buttons when the buttons
    /// need the room.
    pub foot_note_band: Option<Band>,
    /// The **foot's rule** — the **one** pixel `divider` line on the foot's top
    /// edge.
    pub foot_rule: Option<Band>,
    /// The **footer** band: the full-width strip at the panel's bottom that
    /// holds the help toggle, the status text and the buttons; `None` without a foot.
    pub footer: Option<Band>,
    /// The band the foot's note and buttons stand in (right of the help toggle).
    pub foot_band: Option<Band>,
    /// The help toggle: in the footer when the panel has a foot, in the title bar
    /// of a sheet without one, empty in a window without a foot.
    pub help_band: Band,
    /// Where the footer's status text stands, when there is room for it.
    pub status_band: Option<Band>,
    /// The frame the geometry was made for.
    pub frame: PanelFrame,
    /// The [`crate::modal::ModalRow::Nav`] row that stands in the left rail of a
    /// window-framed editor, if the panel has one.
    pub nav_row: Option<usize>,
    /// The room the rail takes from the rows after it (its width and the gap to
    /// the content); `0.0` without a rail.
    pub rail_w: f32,
}

impl PanelGeometry {
    /// The inner width the rows get at `row`: the panel's less both pads, and less
    /// the rail for a row that stands to its right.
    pub fn row_inner_w(&self, cfg: &ChromeConfig, row: usize) -> f32 {
        let rail = match self.nav_row {
            Some(nav) if row > nav => self.rail_w,
            _ => 0.0,
        };
        (self.band.w - modal_pad(cfg) * 2.0 - rail).max(0.0)
    }
}

/// The index of the [`crate::modal::ModalRow::Pin`] marker, when the panel has a
/// pinned footer: the rows after it never scroll.
pub fn pin_index(rows: &[crate::modal::ModalRow]) -> Option<usize> {
    rows.iter()
        .position(|row| matches!(row, crate::modal::ModalRow::Pin))
}

/// A panel's own padding — the air between its frame and its content.
///
/// ## Why it is not the density's padding
///
/// It was `pad_px(1.0)` before that — a spacing unit of **one pixel** written into
/// the call, so every panel (the host-key dialogs, settings, help) had 2 px of padding
/// and its widest row touched the border. The Windows capture of the changed-key dialog
/// is where it showed; `tests/look.rs::a_panel_is_padded_by_the_spacing_grid` pins it.
/// How far a disclosure body is indented: to the x of the header's title
/// (padding, chevron, padding), the same arithmetic `paint_expander` uses.
pub(super) fn nested_indent(cfg: &ChromeConfig, m: &Measurer) -> f32 {
    let pad = crate::design::tokens(cfg).spacing.md;
    let side = (m.px * 0.6).round().max(crate::design::fixed::MIN_CHEVRON);
    pad + side + pad
}

pub fn modal_pad(cfg: &ChromeConfig) -> f32 {
    crate::look::FormTokens::from(cfg).panel_pad
}

/// The height of **one line** of a panel's rows: the body line (20 px at
/// scale 1), on the spacing grid. A text row is as many of these as its text
/// has lines; a control row is taller (the control's own 32 px) and says so in
/// its own height.
pub fn modal_line_h(cfg: &ChromeConfig) -> f32 {
    crate::type_scale::on_grid(crate::design::tokens(cfg).type_size.body_line, cfg)
}

/// The measurer a panel is laid out and drawn with: the same face at the
/// body size (14 px at scale 1), whatever size the caller measured the chrome at.
///
/// Setting the size **absolutely** makes it idempotent, so every entry point of
/// the panel code applies it and a caller that has not (a test, the app) still
/// gets the same geometry as the painter.
pub fn modal_measurer<'f>(m: &Measurer<'f>, cfg: &ChromeConfig) -> Measurer<'f> {
    m.with_px(crate::design::tokens(cfg).type_size.body)
}

/// The height of the panel's title bar: one **title row**, on the spacing grid.
///
/// ## Why a title row and not a line of body text
///
/// A title measured with the body's line would be a heading whose box is shorter than
/// its own glyphs — the top of the title touching the panel's padding and the bottom
/// overlapping the first row.
///
/// The height comes from the same [`row_height`] the rows use, measured with the face at
/// [`Level::Title`]'s size, so the title is one grid step as well: the panel's own
/// arithmetic (`modal_geometry`) then adds whole row heights and whole paddings and the
/// result is a panel whose every edge lands on `ui.spacing_unit`.
///
/// Because the title bar became a **control**: the hit map makes it a target
/// ([`Hit::ModalTitleBar`]), the painter draws the title and the close in it, and the
/// window's drag clamps the panel to the window with this height. Three callers, one
/// number — a second arithmetic in any of them is a bar grabbed at a height it is not
/// drawn at.
pub fn modal_title_h(_m: &Measurer, cfg: &ChromeConfig) -> f32 {
    crate::type_scale::on_grid(crate::design::tokens(cfg).type_size.dialog_title_line, cfg)
}

/// The air between a panel's title rule and its first row (second design
/// pass, B4): 16 px of clear air under the 1 px rule. Counted by the geometry,
/// the page capacity and the row bands alike.
pub fn modal_body_gap(cfg: &ChromeConfig) -> f32 {
    body_gap_for(cfg, active_dialog_frame().0.client().is_some())
}

/// The body gap for a sheet or a dialog window (B4): 16 px of air under the
/// title rule in a window; the in-window sheet keeps its tighter 8 px so the
/// popup rule (no scroll at 1169x635) still holds for the tunnel form.
fn body_gap_for(cfg: &ChromeConfig, windowed: bool) -> f32 {
    if windowed {
        crate::design::tokens(cfg).spacing.lg.round() + crate::look::FormTokens::from(cfg).hairline
    } else {
        crate::design::tokens(cfg).spacing.sm.round()
    }
}

/// The width a panel's **text rows** are wrapped at.
///
/// ## Why the terminal's inner width and not the panel's
///
/// The panel's own width is the width of its **widest row**, and a text row is
/// measured by its **whole** text — so a panel that holds a long sentence is as wide
/// as the terminal, and a panel of short rows is as wide as they are. The wrap width
/// has to be a number that does **not** depend on the text it is asked about, or the
/// two chase each other: a wider panel fits more words on a line, and a line that
/// fits more words is a text that needs fewer lines.
///
/// The terminal band's **inner width** is fixed by the layout, so it is not circular —
/// and it is the width the panel is **capped** at, so a text row is never wrapped
/// narrower than the room it has. It is also the same number for the geometry, for
/// the painter and for the scroll, which is the point: three answers to "how wide is
/// a line" is a row that is counted at one width and drawn at another.
///
/// ## Why it does not depend on the **title**
///
/// The title widens the panel, and a wider panel holds more words on a line — but a
/// text row that is narrower than the panel is **not wrapped at all** (it fits), so
/// the title changes the panel's width and not the number of lines a text row takes.
/// That is why [`modal_scroll_to_reveal`] — which has no title to offer — counts the
/// same lines the painter draws.
pub fn modal_wrap_width(l: &Layout, cfg: &ChromeConfig) -> f32 {
    (l.terminal.w - modal_pad(cfg) * 2.0).max(0.0)
}

/// Breaks a row's text onto **continuation lines** at word boundaries.
///
/// ## What it is for
///
/// A panel row used to be **one line**, and a sentence that did not fit was **cut** —
/// `…or the serve…`, which is the half of the warning that tells a person what to do.
/// The fix at the time was to write the sentence as **several rows**, which moves the
/// problem to every dialog that is written afterwards. This is the other fix: the row
/// breaks itself.
///
/// ## The rules
///
/// - The break is at a **word boundary**. A word is never split, because half a word
///   on the end of a line is a word nobody can read.
/// - A **word wider than the line** is **cut** (`…`), as it was before the wrap
///   existed, and it is on a line **of its own**: a line that starts with half a
///   word and continues it is a line nobody can read either.
/// - The whitespace at a **break is consumed** — the line does not end with a space,
///   and the lines put back together are the text that was there.
/// - A text that **fits** is **one line**, unchanged: the wrap is not a reflow, and a
///   row that fits is not made into two rows to be tidy.
///
/// ## Why the width is in **pixels** and not in characters
///
/// Because the panel's rows are drawn with the window's **own** face, and a
/// proportional face has no character count that describes its width. The measure is
/// the same one the painter draws with ([`Measurer`]), so a line that is "full" is a
/// line the panel has no room for.
pub fn wrap_row_text(m: &Measurer, text: &str, width: f32) -> Vec<String> {
    // A **newline** is a **line break**, and never a glyph.
    //
    // The *Paste* panel's findings were one sentence with a newline in the
    // middle, and the newline was drawn as a **visible mark** where the value
    // began — the label column looked cut at *the text is piped into sh|*. A
    // row's text is text, and a text's newline breaks the line.
    if text.contains('\n') {
        let mut lines = Vec::new();
        for part in text.split('\n') {
            lines.extend(wrap_row_text(m, part, width));
        }
        return lines;
    }
    // A width of nothing, or a text that fits, is **one line** — the text itself.
    if width <= 0.0 || m.width(text) <= width {
        return vec![text.to_string()];
    }
    // The text is split into **words and the whitespace that follows them**, so the
    // words keep the spacing they had: a line that is broken loses the whitespace at
    // the break and nothing else.
    let mut segments: Vec<(&str, &str)> = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let word_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let (word, after) = rest.split_at(word_end);
        let ws_len = after.len() - after.trim_start().len();
        let (ws, tail) = after.split_at(ws_len);
        segments.push((word, ws));
        rest = tail;
    }
    if segments.is_empty() {
        return vec![text.to_string()];
    }
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    let mut line_w = 0.0f32;
    // The whitespace that follows the **last word on the line** — the one that would
    // separate it from the next word, and the one a break consumes.
    let mut sep = "";
    for (word, after) in segments {
        let word_w = m.width(word);
        let sep_w = if line.is_empty() { 0.0 } else { m.width(sep) };
        if !line.is_empty() && line_w + sep_w + word_w > width {
            // The word does not fit on this line: the line ends here, and the
            // whitespace at the break is **consumed** — a line that ended with a
            // space would be a line with a space the reader cannot see.
            lines.push(std::mem::take(&mut line));
            line_w = 0.0;
        }
        if !line.is_empty() {
            line.push_str(sep);
            line_w += m.width(sep);
        }
        if word_w > width {
            // A **word** wider than the line (a path, an address, a long
            // error token) is **broken by characters** onto as many lines as
            // it needs, and never cut with an ellipsis: an error is shown
            // whole, or it is not shown as an error. (The line before it was
            // closed above: the word starts a line.)
            let mut piece = String::new();
            for ch in word.chars() {
                piece.push(ch);
                if m.width(&piece) > width && piece.chars().count() > 1 {
                    piece.pop();
                    // Break after the last path separator when the piece has
                    // one, so a path breaks between its parts and not inside
                    // a name.
                    match piece.rfind(['/', '\\']).filter(|&i| i + 1 < piece.len()) {
                        Some(i) => {
                            let tail = piece.split_off(i + 1);
                            lines.push(std::mem::take(&mut piece));
                            piece = tail;
                        }
                        None => lines.push(std::mem::take(&mut piece)),
                    }
                    piece.push(ch);
                }
            }
            line = piece;
            line_w = m.width(&line);
            sep = after;
            continue;
        }
        line.push_str(word);
        line_w += word_w;
        sep = after;
    }
    if !line.is_empty() {
        lines.push(line);
    }
    if lines.is_empty() {
        lines.push(text.to_string());
    }
    lines
}

pub(super) fn wrap_modal_help(
    m: &Measurer,
    cfg: &ChromeConfig,
    text: &str,
    width: f32,
) -> Vec<String> {
    let help = m.with_px(crate::design::tokens(cfg).type_size.secondary);
    let mut lines = wrap_row_text(&help, text, width);
    if lines.len() > 2 {
        lines.truncate(2);
        if let Some(last) = lines.last_mut() {
            *last = help.ellipsize(&format!("{}…", last.trim_end_matches('…')), width);
        }
    }
    lines
}

/// How many **lines** a row of a panel takes at this width.
///
/// ## Why this and not [`crate::modal::ModalRow::lines`]
///
/// Because that one cannot know the answer: a row that **wraps** is as tall as the
/// text needs, and the text needs a **width** to be wrapped at. The row type knows
/// its own text and not the panel it is in, so the panel's geometry asks this
/// instead — and the painter and the scroll ask it through the **same** function,
/// so a row cannot be counted at one height and drawn at another.
///
/// Only the two **read-only** row kinds wrap ([`crate::modal::ModalRow::Text`] and
/// [`crate::modal::ModalRow::Status`]). The rows that hold a **control** — an
/// input, a choice, a select, a list, a button bar — stay one line, because a
/// control that is taller than the row it is in is a control the pointer cannot find.
///
/// ## The one exception: the sheet's strip
///
/// A [`crate::modal::ModalRow::Tabs`] row is **taller than one row** on purpose —
/// it holds **two** things: the page's own tab bar
/// ([`ChromeConfig::tab_bar_height`]) with the crown the page's strip needs
/// above it ([`ChromeConfig::corner_radius`]), and the **group box's legend**,
/// which stands on the frame's top edge below the strip. The two are the
/// sheet's own: a tab strip with no room for the legend below it would draw the
/// legend **over** the strip's own band, and a legend with its top cut off is a
/// word a person cannot read.
///
/// The height is counted in **whole rows** — the largest count whose height
/// reaches the strip's and the legend's — because [`modal_geometry`] spends its
/// rows in *lines* and the row's band is [`modal_row_band`]'s, which turns a line
/// count back into pixels: a strip laid out in fractional rows would have been a
/// band the band-chooser cannot name. The strip draws at the band's **top** (the
/// crown above it), and the slack the rounding left is the legend's line below
/// it.
/// The **lines** a row takes, with the width a **help line** wraps to.
///
/// The help line is **narrower** than the row it stands in: it is wrapped to the
/// **control's** width and not to the form's own, so its line count has to be counted
/// with the same width the painter wraps it with — a row counted with the wide width
/// and drawn with the narrow one is a row whose last line is cut off. The rows of the
/// body line height that hold `px` pixels.
fn lines_for_px(cfg: &ChromeConfig, px: f32) -> usize {
    (px / modal_line_h(cfg)).ceil().max(1.0) as usize
}

/// The height of a multi-line field of `rows` rows: the rows and `sm` of air above and
/// below them.
pub(super) fn multiline_h(cfg: &ChromeConfig, rows: usize) -> f32 {
    rows as f32 * modal_line_h(cfg) + 2.0 * crate::design::tokens(cfg).spacing.sm
}

pub(super) const INFOBAR_ICON_W: f32 = crate::design::fixed::INFOBAR_ICON_W;
pub(super) const STEPS_H: f32 = crate::design::fixed::STEPS_H;

pub(super) fn modal_row_lines_in(
    row: &crate::modal::ModalRow,
    m: &Measurer,
    cfg: &ChromeConfig,
    wrap_width: f32,
    help_width: f32,
) -> usize {
    match row {
        crate::modal::ModalRow::Tabs { .. } => {
            let strip_h = crate::type_scale::on_grid(cfg.tab_bar_height, cfg)
                + crate::type_scale::on_grid(cfg.corner_radius, cfg);
            let row_h = modal_line_h(cfg);
            // The **legend's line**: the group box's legend is a line of its
            // own (the page's own legend, the same `mark` the page's
            // [`crate::widgets::group_box`] measures) and the gap below it.
            let legend_h = crate::type_scale::on_grid(m.line_height(), cfg) + cfg.units(1.0);
            ((strip_h + legend_h) / row_h).ceil().max(1.0) as usize
        }
        crate::modal::ModalRow::Text(text) => wrap_row_text(m, text, wrap_width).len().max(1),
        // A nested line is help-role text, indented under its header's title.
        crate::modal::ModalRow::Nested(text) => {
            wrap_modal_help(m, cfg, text, (wrap_width - nested_indent(cfg, m)).max(0.0))
                .len()
                .max(1)
        }
        // The rows: an info bar is its wrapped sentence between two paddings, an
        // expander a 48 px header (and its rows when open), a nav list 36 px an item,
        // a step indicator a dot line and a label line.
        crate::modal::ModalRow::Input { field, .. } if field.is_multiline() => {
            lines_for_px(cfg, multiline_h(cfg, field.rows()))
        }
        crate::modal::ModalRow::InfoBar { text, .. } => {
            let metrics = crate::design::tokens(cfg).metrics;
            let room =
                (wrap_width - 2.0 * metrics.infobar_pad_h - INFOBAR_ICON_W * cfg.scale).max(0.0);
            let h = wrap_row_text(m, text, room).len().max(1) as f32
                * crate::design::tokens(cfg).type_size.body_line
                + 2.0 * metrics.infobar_pad_v;
            lines_for_px(cfg, h)
        }
        crate::modal::ModalRow::Expander { rows, open, .. } => {
            let metrics = crate::design::tokens(cfg).metrics;
            let inner: usize = if *open {
                rows.iter()
                    .map(|r| modal_row_lines_in(r, m, cfg, wrap_width, help_width))
                    .sum()
            } else {
                0
            };
            lines_for_px(cfg, metrics.expander_h) + inner
        }
        crate::modal::ModalRow::Nav { items, .. } => {
            let metrics = crate::design::tokens(cfg).metrics;
            lines_for_px(cfg, metrics.nav_item_h * items.len().max(1) as f32)
        }
        crate::modal::ModalRow::Steps { .. } => lines_for_px(cfg, STEPS_H * cfg.scale),
        crate::modal::ModalRow::Status { text, .. } => {
            if text.is_empty() {
                0
            } else {
                wrap_row_text(m, text, wrap_width).len().max(1)
            }
        }
        // A **help line** wraps to the **control's** width. An empty help
        // line is no line at all.
        crate::modal::ModalRow::Help(text) if text.is_empty() => 0,
        crate::modal::ModalRow::Help(text) => {
            wrap_modal_help(m, cfg, text, help_width).len().max(1)
        }
        crate::modal::ModalRow::Disclosure {
            content, expanded, ..
        } => {
            1 + if *expanded {
                content
                    .iter()
                    .map(|line| wrap_modal_help(m, cfg, line, help_width).len().max(1))
                    .sum::<usize>()
            } else {
                0
            }
        }
        // A **labelled** row's **value** is the control column's, and it wraps
        // there — the label stands in the label column and the value is what
        // the control column holds.
        crate::modal::ModalRow::Labelled { value, .. } => {
            wrap_row_text(m, value, help_width).len().max(1)
        }
        // A row of **buttons** is as tall as the **lines of buttons** it
        // needs: a foot that does not fit one line wraps onto a second one,
        // and the row is as tall as the two lines and the eight pixels between
        // them.
        crate::modal::ModalRow::Buttons { buttons, .. } => {
            buttons_row_band_lines(m, cfg, buttons, wrap_width)
        }
        // A **list's** rows are as tall as a **button** plus eight pixels of
        // air: a row of text as tall as the panel's own row height crowds
        // the next one, and the list reads as a wall of text.
        //
        // The count is in **row heights** — the panel's own unit — so the
        // items divide the row's height evenly and the list fills its row
        // rather than hugging its top.
        crate::modal::ModalRow::List {
            visible,
            items: list_items,
            ..
        } => {
            let item_h = (m.px * 1.85).round();
            let row_h = modal_line_h(cfg);
            // A window reserves the full list height (B6); the in-window sheet
            // keeps its compact height so the popup rule holds at 1169x635.
            let shown = if active_dialog_frame().0.client().is_some() {
                (*visible).max(1)
            } else {
                (*visible).min(list_items.len().max(1)).max(1)
            };
            let items = shown as f32;
            (items * item_h / row_h).round().max(1.0) as usize
        }
        other => other.lines(),
    }
}

/// The index of the panel's **foot** — its last row of buttons — or `None`.
///
/// The foot is the panel's last row when it is a row of buttons: it stands
/// under a rule of its own and has its own padding, and it is right-aligned
/// by that fact and not by a flag the caller remembered to set.
pub(super) fn foot_index(rows: &[crate::modal::ModalRow]) -> Option<usize> {
    let last = rows.len().checked_sub(1)?;
    matches!(rows[last], crate::modal::ModalRow::Buttons { .. }).then_some(last)
}

/// Every row's **line count**.
///
/// The foot is **not** counted differently here: its padding is **pixels** the
/// panel's height carries on top of the rows (`foot_extra_h`), and a margin
/// measured in whole rows would swallow a row of the panel's content.
///
/// The **foot's own width** is a separate number because the foot is not in the
/// content's column: a form page's rows live in the content — at most 760 px,
/// left-aligned — while the foot stands on the **page's** own width. A foot
/// measured against the content's width would wrap a line earlier than it does,
/// and the buttons would not be where they are drawn.
/// [`modal_row_lines_with_foot`], with the width a **help line** wraps to.
///
/// The help line's width is the **control's** width and not the form's own, so
/// the row's line count and the painted line agree.
pub(super) fn modal_row_lines_with_foot_in(
    rows: &[crate::modal::ModalRow],
    m: &Measurer,
    cfg: &ChromeConfig,
    body_width: f32,
    foot_width: f32,
    help_width: f32,
) -> Vec<usize> {
    let last = rows.len().saturating_sub(1);
    let table_row = rows
        .iter()
        .position(|r| matches!(r, crate::modal::ModalRow::ColumnHeader(_)));
    let lines: Vec<usize> = rows
        .iter()
        .enumerate()
        .map(|(index, r)| {
            let width = if index == last && foot_index(rows) == Some(index) {
                foot_width
            } else {
                body_width
            };
            // A help line under a table spans the table's width from its left
            // edge (B5), so it has the body's full width.
            let under_table = table_row.is_some_and(|t| index > t)
                && matches!(r, crate::modal::ModalRow::Help(_));
            let row_help_width =
                if (index == 0 && matches!(r, crate::modal::ModalRow::Help(_))) || under_table {
                    body_width
                } else {
                    help_width
                };
            modal_row_lines_in(r, m, cfg, width, row_help_width)
        })
        .collect();
    lines
}

/// The **buttons** of the row at `index`, when it is a row of buttons.
pub(super) fn foot_buttons(
    rows: &[crate::modal::ModalRow],
    index: usize,
) -> &[crate::modal::ModalButton] {
    match rows.get(index) {
        Some(crate::modal::ModalRow::Buttons { buttons, .. }) => buttons,
        _ => &[],
    }
}

/// The height of a row of **buttons** — the lines of buttons and the eight
/// pixels between them.
pub(super) fn buttons_height(cfg: &ChromeConfig, lines: usize) -> f32 {
    if lines == 0 {
        return 0.0;
    }
    let tokens = crate::look::FormTokens::from(cfg);
    lines as f32 * tokens.button_h + (lines as f32 - 1.0) * BUTTON_LINE_GAP
}

/// The foot's **extra height** in pixels — the padding above and below its
/// buttons.
///
/// The foot's **band** is the buttons themselves. It is **pixels** and not
/// lines: a foot's padding is the frame's margin, and a margin measured in
/// whole rows would swallow a row of the panel's content.
pub(super) fn foot_extra_h(cfg: &ChromeConfig) -> f32 {
    // 8 + 12: 20 px of air around the buttons.
    let spacing = crate::design::tokens(cfg).spacing;
    spacing.sm + spacing.md
}

/// The narrowest a panel is, in pixels at **96 dpi**.
///
/// ## Why 420 and why not a settings key
///
/// It is not a person's setting — a panel is not narrower than its own rows *and*
/// not narrower than a dialog a person can read — and a key nobody asked for is a
/// key that has to be documented and migrated.
pub(super) use crate::design::fixed::PANEL_MAX_W as MODAL_MAX_W_PX_96;
pub(super) use crate::design::fixed::PANEL_MIN_W as MODAL_MIN_W_PX_96;
pub(super) use crate::design::fixed::PANEL_TWO_COLUMN_W as MODAL_TWO_COLUMN_CHOICES_PX_96;

/// The panel's minimum width at this chrome's own scale, in physical pixels.
///
/// ## The two conversions, and why they are the chrome's
///
/// 420 px is a number at **96 dpi**; this window's pixels may be denser, and
/// `cfg.px_per_pt` is the conversion the whole window already uses (it is how the
/// type scale and `font_px` become pixels). `cfg.scale` is the interface's own
/// scale — `ui.ui_scale` × the window's factor × the runtime zoom — so a panel in
/// a zoomed interface grows with the text in it. Reading either from a literal here
/// would be a second copy of a conversion the schema owns.
pub(super) fn modal_min_w(cfg: &ChromeConfig) -> f32 {
    const PX_PER_PT_AT_96: f32 = 96.0 / 72.0;
    MODAL_MIN_W_PX_96 / PX_PER_PT_AT_96 * cfg.px_per_pt * cfg.scale
}

/// The air between two **rows** of a panel — the grid's own base step.
///
/// ## Why **four** pixels and not eight
///
/// Because the unified design system's control height is **28 px** and the
/// popup rule forbids a scroll at 1169 × 635: a form whose rows are 28 px
/// tall and eight pixels apart is a form that carries one row less at the
/// 1169×635 window than it did before — and the *New session* form is eleven
/// rows long.
///
/// Four pixels is the **grid's own step** (`ui.spacing_unit`), so the rows
/// stay on the rhythm, and the air between a control and the next row's label
/// is the control's own padding plus the grid's step — which is what a
/// compact Windows form looks like.
///
/// The **popup rule's own measurement** is the client area, and a window's
/// **outer** size (the one a person sets) is forty pixels shorter: the form
/// fits the rule's window, and the capture's window is the outer one.
pub(super) fn modal_row_gap(cfg: &ChromeConfig) -> f32 {
    crate::design::tokens(cfg).spacing.xs
}

pub(super) fn modal_width_at_96(cfg: &ChromeConfig, px: f32) -> f32 {
    const PX_PER_PT_AT_96: f32 = 96.0 / 72.0;
    px / PX_PER_PT_AT_96 * cfg.px_per_pt * cfg.scale
}

pub(super) fn modal_max_w(cfg: &ChromeConfig) -> f32 {
    modal_width_at_96(cfg, MODAL_MAX_W_PX_96)
}

/// The widest this panel may be: the form cap, or the **table** cap when the
/// rows hold a table (a column header row).
pub(super) fn modal_max_w_for(
    cfg: &ChromeConfig,
    rows: &[crate::modal::ModalRow],
    window_w: f32,
) -> f32 {
    let table = rows
        .iter()
        .any(|row| matches!(row, crate::modal::ModalRow::ColumnHeader(_)));
    if table {
        // A table's default width follows its content, up to 90 % of the
        // work area (the placement clamps to the monitor's work area); the
        // caller's window is the bound here, so the wide type/comment/fingerprint
        // columns fit instead of being squeezed into an arbitrary 1000 px.
        window_w * 0.95
    } else {
        modal_max_w(cfg)
    }
}

/// The title bar's rectangle: the drag handle, and the row the title is drawn in.
///
/// The **whole** inner width of the panel and one title row of it, because the
/// icon, the title and the close control all share it and a person grabs the bar
/// wherever they can see it.
pub fn modal_title_band(geo: &PanelGeometry, cfg: &ChromeConfig, m: &Measurer) -> Band {
    let m = &modal_measurer(m, cfg);
    let pad = modal_pad(cfg);
    Band::at(
        geo.band.x + pad,
        geo.band.y + pad,
        (geo.band.w - pad * 2.0).max(0.0),
        modal_title_h(m, cfg),
    )
}

/// The close control's rectangle, at the right end of the title bar.
///
/// A **square as tall as the title row**, because that is the air the bar has and
/// a control smaller than the text beside it is a control the pointer hunts for.
/// The icon inside it is `ui.small_icon_px`, so the square is the target and the
/// icon is the picture — the same relationship the tab strip's cross has.
pub fn modal_close_band(geo: &PanelGeometry, cfg: &ChromeConfig, m: &Measurer) -> Band {
    let m = &modal_measurer(m, cfg);
    // The OS draws the close of a window.
    if geo.frame.client().is_some() {
        return Band::at(geo.band.x, geo.band.y, 0.0, 0.0);
    }
    let title = modal_title_band(geo, cfg, m);
    let side = title.h.min(title.w);
    Band::at(title.x + title.w - side, title.y, side, side)
}

/// The help toggle: in the footer's left corner when the panel has a foot,
/// else immediately left of a sheet's close control.
pub fn modal_help_band(geo: &PanelGeometry, _cfg: &ChromeConfig, _m: &Measurer) -> Band {
    geo.help_band
}

/// The title as the panel draws it: its text, cut to the room beside the close
/// control (and the help toggle when that stands in the title row), and the size
/// it is drawn at. A title the room cannot hold at the full size (20 px) steps down
/// toward the help size (12 px) before it is cut: a whole name at 12 px beats half
/// of it at 20 px. The painter and the sweep tests read this one function.
pub fn modal_title_fit(
    geo: &PanelGeometry,
    cfg: &ChromeConfig,
    m: &Measurer,
    title: &str,
) -> (String, f32) {
    modal_title_fit_with_icon(geo, cfg, m, title, true)
}

/// The same fit for a panel that may have no icon: without an icon
/// the title starts at the content edge (the title band's own `x`).
pub fn modal_title_fit_with_icon(
    geo: &PanelGeometry,
    cfg: &ChromeConfig,
    m: &Measurer,
    title: &str,
    has_icon: bool,
) -> (String, f32) {
    let m = &modal_measurer(m, cfg);
    let tokens = crate::design::tokens(cfg);
    let mut title_m = m.with_px(tokens.type_size.dialog_title);
    let title_band = modal_title_band(geo, cfg, m);
    let close = modal_close_band(geo, cfg, m);
    let help = geo.help_band;
    let pad = modal_pad(cfg);
    let icon_edge = cfg.small_icon_px.min(title_band.h);
    let title_x = if has_icon {
        title_band.x + icon_edge + pad
    } else {
        title_band.x
    };
    let mut right_edge = if close.is_empty() {
        title_band.x + title_band.w
    } else {
        close.x
    };
    if !help.is_empty() && help.y < title_band.y + title_band.h {
        right_edge = right_edge.min(help.x);
    }
    let room = (right_edge - pad - title_x).max(0.0);
    let floor_px = tokens.type_size.secondary;
    while title_m.width(title) > room && title_m.px > floor_px {
        title_m = title_m.with_px((title_m.px - 1.0).max(floor_px));
    }
    (title_m.ellipsize(title, room), title_m.px)
}

/// Where a panel goes and how much of it fits.
///
/// ## Where a panel **opens**
///
/// A panel opens **centred on the terminal band** — the area right of the
/// sidebar, below the tab strip — in **both** directions, and it is clamped so
/// that it never leaves the band ([`crate::modal_position::centred_on_band`]).
///
/// The band and not the **window**: a panel centred on the window in a window
/// with a sidebar is drawn **over the sidebar** — and the sidebar is the list
/// of hosts a person is reading, not the surface the question belongs to.
///
/// ## A **drag** still moves it over the whole window
///
/// So the **opening** is the band's and the **dragged** place is the window's.
///
/// ## `origin`, and what `None` means
///
/// `None` is "centred", which is the state a freshly opened panel is in. `Some`
/// is where a drag left it, and it is **clamped again on every frame**
/// ([`crate::modal_position::clamp_origin`]), so a window that shrank between two
/// frames cannot leave the title bar outside it even if the resize path forgot to
/// write the new position down.
///
/// ## Why the height is the **terminal's**, not the rows'
///
/// The visible-row count has to be computed from something that does not depend on it,
/// or the two chase each other: `visible` grows the panel, a bigger panel holds more rows.
/// The terminal band is fixed by the layout, so deriving `visible` from it is not
/// circular, and the panel is then as tall as those rows plus its chrome — clamped to the
/// terminal, which is what makes a panel scroll in a short window instead of running off
/// it. It is also **shorter** than the window, so a clamped panel always fits under its
/// title bar.
pub fn modal_geometry(
    l: &Layout,
    cfg: &ChromeConfig,
    m: &Measurer,
    title: &str,
    rows: &[crate::modal::ModalRow],
    scroll: usize,
    origin: Option<(f32, f32)>,
) -> PanelGeometry {
    modal_geometry_with_help(l, cfg, m, title, rows, scroll, origin, true)
}

/// Modal geometry with the per-popup help visibility applied before measuring the body.
// The geometry entry point takes the panel's independent layout, content,
// scroll and visibility facts directly; a wrapper struct would obscure these
// at every caller and at the tests that prove the measured geometry.
#[allow(clippy::too_many_arguments)]
pub fn modal_geometry_with_help(
    l: &Layout,
    cfg: &ChromeConfig,
    m: &Measurer,
    title: &str,
    rows: &[crate::modal::ModalRow],
    scroll: usize,
    origin: Option<(f32, f32)>,
    help_visible: bool,
) -> PanelGeometry {
    let (frame, kind) = active_dialog_frame();
    modal_geometry_framed(
        l,
        cfg,
        m,
        title,
        rows,
        scroll,
        origin,
        help_visible,
        frame,
        kind,
    )
}

thread_local! {
    /// The frame the panel functions of this thread are asked for: a sheet unless a
    /// dialog window's body is being painted or hit-tested ([`with_dialog_frame`]).
    static ACTIVE_FRAME: std::cell::Cell<(PanelFrame, crate::modal::PanelKind)> =
        const { std::cell::Cell::new((PanelFrame::Sheet, crate::modal::PanelKind::SmallForm)) };
}

fn active_dialog_frame() -> (PanelFrame, crate::modal::PanelKind) {
    ACTIVE_FRAME.with(std::cell::Cell::get)
}

thread_local! {
    /// The current panel's minimum body rows (B6): 0 unless a checklist panel
    /// asked for at least eight rows' height.
    static ACTIVE_MIN_ROWS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Runs `f` with the panel's minimum body rows (B6) in scope.
pub fn with_modal_min_rows<R>(rows: usize, f: impl FnOnce() -> R) -> R {
    struct Restore(usize);
    impl Drop for Restore {
        fn drop(&mut self) {
            ACTIVE_MIN_ROWS.with(|cell| cell.set(self.0));
        }
    }
    let _restore = Restore(ACTIVE_MIN_ROWS.with(|cell| cell.replace(rows)));
    f()
}

pub(super) fn active_min_rows() -> usize {
    ACTIVE_MIN_ROWS.with(std::cell::Cell::get)
}

/// Runs `f` with every panel geometry question of this thread answered for the
/// body of a dialog window (`frame`, `kind`), and restores the sheet afterwards.
///
/// The sheet helpers (`sheet_layout`, `sheet_select_popup`, `modal_scroll_to_reveal`,
/// `modal_last_scroll`, ...) all derive from [`modal_geometry_with_help`]; one scope
/// makes all of them agree with the painter, which is the rule this layer exists for.
pub fn with_dialog_frame<R>(
    frame: PanelFrame,
    kind: crate::modal::PanelKind,
    f: impl FnOnce() -> R,
) -> R {
    struct Restore((PanelFrame, crate::modal::PanelKind));
    impl Drop for Restore {
        fn drop(&mut self) {
            ACTIVE_FRAME.with(|cell| cell.set(self.0));
        }
    }
    let _restore = Restore(ACTIVE_FRAME.with(|cell| cell.replace((frame, kind))));
    f()
}

/// The geometry of a panel in a frame: the sheet's, or the body of a
/// dialog window whose band is its client band. `kind` picks the footer's height.
///
/// For a window frame the caller's `l` is a layout whose window and terminal bands
/// are the client band (see [`dialog_layout`]).
#[allow(clippy::too_many_arguments)]
pub fn modal_geometry_framed(
    l: &Layout,
    cfg: &ChromeConfig,
    m: &Measurer,
    title: &str,
    rows: &[crate::modal::ModalRow],
    scroll: usize,
    origin: Option<(f32, f32)>,
    help_visible: bool,
    frame: PanelFrame,
    kind: crate::modal::PanelKind,
) -> PanelGeometry {
    let geo = modal_geometry_grown(
        l,
        cfg,
        m,
        title,
        rows,
        scroll,
        origin,
        help_visible,
        frame,
        kind,
        0.0,
    );
    // A window taller than its content gives the surplus to the rows
    // that can use it (a list, a table, a multi-line field), never to empty
    // space between rows. Only when every body row is already shown.
    let Some(client) = frame.client() else {
        return geo;
    };
    if !has_growable_row(rows) {
        return geo;
    }
    let body_end = geo.foot.unwrap_or(rows.len());
    if geo.visible < body_end.saturating_sub(geo.scroll) {
        // A window shorter than its content first shrinks the lists and
        // multi-line fields (down to three rows) before anything scrolls.
        let tall = Band::at(
            client.x,
            client.y,
            client.w,
            client
                .h
                .max(crate::design::fixed::LAYOUT_PROBE_H * cfg.scale),
        );
        let all = modal_geometry_grown(
            l,
            cfg,
            m,
            title,
            rows,
            0,
            origin,
            help_visible,
            PanelFrame::Window { client: tall },
            kind,
            0.0,
        );
        let deficit = all.natural_h - client.h;
        if deficit < 1.0 {
            return geo;
        }
        return modal_geometry_grown(
            l,
            cfg,
            m,
            title,
            rows,
            scroll,
            origin,
            help_visible,
            frame,
            kind,
            -deficit,
        );
    }
    let free = client.h - geo.natural_h;
    if free < 1.0 {
        return geo;
    }
    modal_geometry_grown(
        l,
        cfg,
        m,
        title,
        rows,
        scroll,
        origin,
        help_visible,
        frame,
        kind,
        free,
    )
}

/// The geometry of a window frame at its content's own size: no surplus height
/// is given to the growable rows (the window's natural height is measured with
/// this, so the answer does not depend on the band it is measured in).
#[allow(clippy::too_many_arguments)]
pub fn modal_geometry_natural(
    l: &Layout,
    cfg: &ChromeConfig,
    m: &Measurer,
    title: &str,
    rows: &[crate::modal::ModalRow],
    help_visible: bool,
    frame: PanelFrame,
    kind: crate::modal::PanelKind,
) -> PanelGeometry {
    modal_geometry_grown(
        l,
        cfg,
        m,
        title,
        rows,
        0,
        None,
        help_visible,
        frame,
        kind,
        0.0,
    )
}

/// Whether a row takes the surplus height of a window.
fn is_growable_row(row: &crate::modal::ModalRow) -> bool {
    match row {
        crate::modal::ModalRow::List { .. } => true,
        crate::modal::ModalRow::Input { field, .. } => field.is_multiline(),
        _ => false,
    }
}

fn has_growable_row(rows: &[crate::modal::ModalRow]) -> bool {
    rows.iter().any(is_growable_row)
}

/// The height of one list item.
pub(super) fn list_item_h(m: &Measurer) -> f32 {
    (m.px * 1.85).round()
}

/// Gives `extra` pixels to the growable rows, in whole units of their own line.
fn grow_rows(
    panel: &PanelMeasure<'_, '_>,
    row_lines: &mut [usize],
    row_heights: &mut [f32],
    extra: f32,
) {
    let growable: Vec<usize> = panel
        .rows
        .iter()
        .enumerate()
        .filter(|(i, row)| is_growable_row(row) && row_heights[*i] > 0.0)
        .map(|(i, _)| i)
        .collect();
    if growable.is_empty() {
        return;
    }
    let share = extra / growable.len() as f32;
    for i in growable {
        let unit = match &panel.rows[i] {
            crate::modal::ModalRow::List { .. } => list_item_h(panel.m),
            _ => panel.row_h,
        }
        .max(1.0);
        if share >= 0.0 {
            let grown = (share / unit).floor() * unit;
            if grown > 0.0 {
                row_heights[i] += grown;
                row_lines[i] += (grown / panel.row_h).ceil() as usize;
            }
        } else {
            // Shrink, keeping three rows (or the row's own count if smaller).
            let shown = (row_heights[i] / unit).floor();
            let removable = (shown - crate::design::fixed::MIN_SHRUNK_ROWS).max(0.0);
            let cut = ((-share / unit).ceil()).min(removable) * unit;
            if cut > 0.0 {
                row_heights[i] -= cut;
                row_lines[i] = ((row_heights[i] / panel.row_h).ceil() as usize).max(1);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn modal_geometry_grown(
    l: &Layout,
    cfg: &ChromeConfig,
    m: &Measurer,
    title: &str,
    rows: &[crate::modal::ModalRow],
    scroll: usize,
    origin: Option<(f32, f32)>,
    help_visible: bool,
    frame: PanelFrame,
    kind: crate::modal::PanelKind,
    extra: f32,
) -> PanelGeometry {
    let m = &modal_measurer(m, cfg);
    let fixed = frame.client();
    let pad = modal_pad(cfg);
    // The height of **one line** of a panel: the type scale's own row height. A row is
    // one of these per line of text it holds, so a row is never shorter than the text in
    // it. The title is measured with its own level's face, and its height is one title
    // row, not a body line.
    let row_h = modal_line_h(cfg);
    let title_h = modal_title_h(m, cfg);
    // The title bar (above) is the bar; the body starts a gap below it.
    let title_body_h = title_h + body_gap_for(cfg, fixed.is_some());
    let title_m = m.with_px(crate::design::tokens(cfg).type_size.dialog_title);
    // A **table** dialog may take the whole window's width (it is centred on the
    // window when it is wider than the terminal band), so a window narrowed by
    // the sidebar does not squeeze the columns.
    let is_table = rows
        .iter()
        .any(|row| matches!(row, crate::modal::ModalRow::ColumnHeader(_)));
    let inner_w = if let Some(client) = fixed {
        (client.w - pad * 2.0).max(0.0)
    } else if is_table {
        ((l.window.w * 0.95).max(l.terminal.w) - pad * 2.0).max(0.0)
    } else {
        (l.terminal.w - pad * 2.0).max(0.0)
    };
    // The panel's **own values**, gathered once: every question about the panel
    // — its width, the room it may take, the lines of its rows — needs the same
    // handful of them, and they are one struct so that no question takes eight
    // arguments.
    let panel = PanelMeasure {
        l,
        cfg,
        m,
        title_m,
        title,
        rows,
        help_visible,
        inner_w,
        pad,
        row_h,
        title_h,
        title_body_h,
        fixed,
        toggle_w: footer_toggle_w(cfg),
    };
    let (preferred_w, wants_choice_columns) = modal_preferred_width(&panel);
    // ## The panel's **width** comes **before** the rows are counted
    //
    // Because a row of **buttons** is as tall as the **lines of buttons** it needs, and
    // the number of lines is a function of the width the row has: a foot that does not
    // fit one line wraps onto a second one, and the row is as tall as the two lines and
    // the eight pixels between them.
    //
    // The width does **not** depend on the rows' heights.
    //
    // ## The panel is a shape the window's grid can hold
    //
    // The panel's corner and its size are whole numbers of `ui.spacing_unit`, so a
    // panel lands on the same rhythm as the bands around it instead of half a pixel
    // off it.
    //
    // The arithmetic is four rules, and the order matters:
    //
    // * the **width** goes **up** to the grid (`ceil`), because a panel narrower than
    //   its own text would cut the title — the first thing a reader looks for;
    // * The widest row still contributes (`preferred_w`) but no longer decides alone — a
    //   dialog of four short rows used to be as narrow as those rows, which is what F4
    //   names;
    // * the **height** goes **up** to the grid as well, and if that does not fit in
    //   the terminal band a **row is dropped** rather than the panel drawn off the
    //   grid: a panel that is one row shorter is a smaller claim, and a panel whose
    //   height is not a multiple of the unit is a shape the grid does not have;
    // * the **position** is the dragged origin clamped to the window, or the centred one
    //   rounded to the grid. The drag's own steps are **not** rounded: a panel that
    //   snapped under the hand would stutter.
    //
    // A window too small to hold even one row on the grid keeps its own size, and
    // the panel is clipped — a window that cannot hold a panel is not a window this
    // rule can improve.
    // The panel's corners and its size are whole numbers of the spacing unit.
    let unit = cfg.spacing_unit.max(1.0);
    let up = |v: f32| (v / unit).ceil() * unit;
    let down = |v: f32| (v / unit).floor() * unit;
    let (w, two_column_choices, page_size) =
        modal_panel_width(&panel, preferred_w, wants_choice_columns);
    // The room the panel may take in the terminal band.
    //
    // A **pop-up** is a floating panel over the terminal band, and it is
    // centred there, so its height is capped at the band's height less the
    // 24 px margin. Its body scrolls above that cap and the foot carries the
    // visible-row note.
    //
    // The panel's padding is **inside** the panel, so the padding is paid out
    // of the body once and not out of the band twice. Host Details is the one
    // form that gained an inline chip editor: keep its complete Basic tab
    // visible at the minimum supported window size while retaining the panel's
    // internal padding. The compact spacing is still a visible gap between
    // controls; the other popups keep the standard margin.
    let (compact_tags, max_h, fit_lines) = modal_panel_room(&panel);
    // ## The rows are counted in **lines**, and not in rows
    //
    // A list row is taller than one line, and a panel that counted rows would draw
    // the rows after it **over** it. The lines of the page are the rows' own heights,
    // summed — and a row that does **not** fit whole is not drawn at all, because a
    // half-drawn list is a list whose items are cut in half. The rows are counted in
    // **lines**, and a text row is as many lines as its text needs at the panel's
    // inner width — the same width the painter wraps it at, so a row cannot be
    // counted at one height and drawn at another.
    //
    // The rows' own width is the panel's **inner** width — the panel's width less the
    // padding on both sides — because that is the width the rows are drawn in, and a
    // row of **buttons** is as tall as the lines of buttons it needs in **that**
    // width.
    let inner_panel_w = (w - pad * 2.0).max(0.0);
    // ## A **stacked** row is **two** lines tall
    //
    // A panel with **groups** is a **form**: it has the form page's one label
    // column and the one field width, and a panel too narrow for both puts the
    // field **under** its label — on the row's **second** line.
    //
    // So the row is **two** lines tall, and the geometry has to count it as
    // two: a row counted as one and drawn as two is a row whose label and
    // field are drawn **over each other** — and the row below it is drawn
    // over the field (the *Install key* form's *Browse…* button was under the
    // *Key* field at 800×600).
    //
    // The width is known before the rows are counted (the width does not
    // depend on the rows' **heights**), so the stacking can be settled here.
    // ## The rail: a window-framed editor's navigation list stands at the left
    // of the body, and the rows after it are laid out in what is left.
    let nav_row = fixed.and_then(|_| {
        rows.iter()
            .position(|row| matches!(row, crate::modal::ModalRow::Nav { .. }))
    });
    let rail_w = nav_row.map_or(0.0, |_| {
        crate::design::tokens(cfg).metrics.nav_w + crate::design::tokens(cfg).spacing.lg
    });
    let rows_w = (inner_panel_w - rail_w).max(0.0);
    let (stacked, help_width) = modal_stacked_form(&panel, rows_w);
    let mut row_lines = modal_row_lines(&panel, rows_w, help_width, stacked, two_column_choices);
    if let Some(nav) = nav_row {
        // The rail takes no height in the column: the rows after it start where it does.
        row_lines[nav] = 0;
    }
    let mut row_heights = modal_row_heights(
        &panel,
        &row_lines,
        two_column_choices,
        help_width,
        // The rows above a rail span the whole panel.
        (rows_w, inner_panel_w, nav_row),
    );
    if extra != 0.0 {
        grow_rows(&panel, &mut row_lines, &mut row_heights, extra);
    }
    // A fixed client (a dialog window) that opens one pixel short of a list's
    // rounded line count must shrink the list to the lines that fit, never drop
    // the whole list row and show an empty panel with "rows 1-0 of 1".
    if fixed.is_some() && fit_lines > 0 {
        for i in 0..rows.len() {
            if is_growable_row(&rows[i]) && row_lines[i] > fit_lines {
                row_lines[i] = fit_lines;
                let max_h = fit_lines as f32 * row_h;
                if row_heights[i] > max_h {
                    row_heights[i] = max_h;
                }
            }
        }
    }
    let mut row_gaps = modal_row_gaps(&panel, &row_lines, two_column_choices, compact_tags);
    // B6: a checklist/table/list window shows at least eight rows' height by
    // default, even when it has fewer items, so it does not open as a slit.
    if fixed.is_some() {
        const MIN_LIST_ROWS: usize = 8;
        let min_h = MIN_LIST_ROWS as f32 * panel.row_h;
        let table = rows
            .iter()
            .position(|r| matches!(r, crate::modal::ModalRow::ColumnHeader(_)));
        let checklist = rows.iter().position(|r| {
            matches!(
                r,
                crate::modal::ModalRow::ChoiceColumn { .. }
                    | crate::modal::ModalRow::GroupAction { .. }
            )
        });
        let (start, end) = if let Some(start) = table {
            let end = rows
                .iter()
                .enumerate()
                .skip(start + 1)
                .find(|(_, r)| matches!(r, crate::modal::ModalRow::Buttons { .. }))
                .map_or_else(|| foot_index(rows).unwrap_or(rows.len()), |(i, _)| i);
            (Some(start), end)
        } else if let Some(start) = checklist {
            let end = rows
                .iter()
                .enumerate()
                .skip(start + 1)
                .find(|(_, r)| matches!(r, crate::modal::ModalRow::Buttons { .. }))
                .map_or_else(|| foot_index(rows).unwrap_or(rows.len()), |(i, _)| i);
            (Some(start), end)
        } else if !panel.rows.is_empty() && active_min_rows() > 0 {
            let end = foot_index(rows).unwrap_or(rows.len());
            (Some(0), end)
        } else {
            (None, 0)
        };
        if let Some(start) = start {
            if end > start {
                let block_h: f32 = row_heights[start..end].iter().sum::<f32>()
                    + row_gaps[start..end - 1].iter().sum::<f32>();
                let need = if active_min_rows() > 0 {
                    active_min_rows() as f32 * panel.row_h
                } else {
                    min_h
                };
                if block_h + 0.5 < need && end >= 1 {
                    row_gaps[end - 1] += need - block_h;
                }
            }
        }
    }
    // ## The pinned footer
    //
    // The rows after a `Pin` marker are **not** part of the scrolling body: they
    // are always drawn at the panel's bottom, and their lines are paid for
    // before the body's. `body_end` is where the scrolling rows stop.
    //
    // The **foot** — the panel's last row of buttons — is **not** part of the
    // scrolling body: it stands under a rule of its own with its own padding,
    // and its room is paid for **before** the body's, exactly like the pinned
    // footer's. A foot that took its air out of the body's lines would make a
    // short panel lose a row of its content to the padding around its buttons.
    let (pin, foot, body_end) = modal_pin_and_foot(&panel);
    // The footer's left corner holds the help toggle: the buttons share the
    // rest of the strip.
    let foot_inner_w = if foot.is_some() {
        (inner_panel_w - panel.toggle_w).max(0.0)
    } else {
        inner_panel_w
    };
    let (_foot_button_lines, foot_buttons_h, _) = modal_foot_heights(&panel, foot, foot_inner_w);
    let footer_h_kind = footer_height(cfg, kind);
    let tokens_sp = crate::design::tokens(cfg).spacing;
    // The footer strip is at least 64/72 px and holds the buttons with
    // `lg` of air above and below; the body ends `md` above it. Written as the
    // height the panel adds under the last body row, net of the bottom padding
    // that `pad * 2.0` already counts.
    let footer_of = move |foot_h: f32| (footer_h_kind).max(foot_h + 2.0 * tokens_sp.lg);
    let foot_region = |foot_h: f32| -> f32 {
        if foot.is_some() {
            footer_of(foot_h) + tokens_sp.md - pad
        } else {
            0.0
        }
    };
    // The **foot** is paid for by `foot_region` below: a `Pin` marker right
    // before the foot's buttons row must not reserve that row a second time
    // (B8: it was the ~60 px empty band above the changed-host-key foot).
    let pinned_end = |p: usize| foot.filter(|&f| f > p).unwrap_or(panel.rows.len());
    let pinned_lines: usize = pin.map_or(0, |p| row_lines[p + 1..pinned_end(p)].iter().sum());
    let pinned = pin
        .filter(|_| pinned_lines > 0)
        .map(|p| (p + 1, pinned_lines));
    let fit_lines = fit_lines.saturating_sub(pinned_lines);
    let total_lines: usize = row_lines[..body_end].iter().sum();
    let from = scroll.min(body_end);
    // The **foot's** own facts, and where the scrolling body ends — the values
    // the note's question needs.
    let foot_facts = ModalFoot {
        body_end,
        from,
        inner_panel_w,
        has_foot: foot.is_some(),
        foot,
        foot_buttons_h,
    };
    let foot_facts = ModalFoot {
        inner_panel_w: foot_inner_w,
        ..foot_facts
    };
    // ## The note's **line**
    //
    // The note is the `rows 12–27 of 34` line, and it belongs to the **foot**:
    // it stands on the foot's **left**, on the foot's **first line**, and when
    // the buttons need that room it stands on a line of its own **above** them.
    //
    // So a panel **with** a foot gives the body no line for it, and a panel
    // **without** one keeps the note in the panel's **last line** — the line
    // the body reserves for it, as it always did.
    //
    // The note counts the **body's** rows and not the panel's: the foot is not
    // a row a person scrolls to, and a panel whose body fits says nothing.
    // That is what the old note got wrong — it counted the foot, so every
    // panel with a foot said "rows 1–1 of 2" over its own body.
    let has_foot = foot.is_some();
    let avail = if !has_foot && total_lines > fit_lines {
        // The note's line is reserved in the body: the panel's last line is
        // the note's, and the rows above it stop one line short.
        fit_lines.saturating_sub(1)
    } else {
        fit_lines
    };
    let mut used = 0usize;
    let mut visible = 0usize;
    for h in row_lines[..body_end].iter().skip(from) {
        if used + h > avail {
            break;
        }
        used += h;
        visible += 1;
    }
    // ## The **note** and the foot's height
    //
    // The note's presence and the foot's height are **one** fact: the note
    // needs a line of its own exactly when the buttons and the note do not fit
    // side by side, and the foot's height is the buttons' height **plus** that
    // line. So they are settled together, and the settling **converges**: the
    // note appears (and the foot grows) as the loop below gives a row back to
    // the foot.
    // The width the note and the buttons need **side by side**: the note's own
    // width and the **first line** of the foot's buttons.
    //
    // A panel with **no foot** keeps the note in its **last line**, and that
    // line is a line of the panel's height.
    //
    // All of it is settled by [`modal_note_and_foot`], which is asked again
    // for every row the loop gives back to the foot.
    let tokens = crate::look::FormTokens::from(cfg);
    // The line count is the scroll budget, but rows such as Help and Disclosure
    // have a smaller exact pixel height. The panel itself must sum the same
    // heights its row bands use or the foot is pushed below the content.
    let pinned_height = pin.map_or(0.0, |p| row_heights[p + 1..pinned_end(p)].iter().sum());
    let visible_height =
        |visible: usize| row_heights[from..from + visible].iter().sum::<f32>() + pinned_height;
    let foot_h = foot_buttons_h;
    let mut panel_h = title_body_h
        + visible_height(visible)
        + row_gaps[from..from + visible].iter().sum::<f32>()
        + foot_region(foot_h)
        + pad * 2.0;
    let h_max = down(max_h);
    // The loop gives rows back to the foot until the panel fits — and the
    // note's line is part of the foot, so it is settled **inside** the loop.
    while visible > 0 && h_max > 0.0 && up(panel_h) > h_max {
        used -= row_lines[from + visible - 1];
        visible -= 1;
        let (_note, foot_h, body_note_line) = modal_note_and_foot(&panel, &foot_facts, visible);
        panel_h = title_body_h
            + visible_height(visible)
            + row_gaps[from..from + visible].iter().sum::<f32>()
            + foot_region(foot_h)
            + body_note_line
            + pad * 2.0;
    }
    // The note of the **final** page: the panel that is drawn is the panel the
    // note describes.
    let (note, foot_h, body_note_line) = modal_note_and_foot(&panel, &foot_facts, visible);
    panel_h = title_body_h
        + visible_height(visible)
        + row_gaps[from..from + visible].iter().sum::<f32>()
        + foot_region(foot_h)
        + body_note_line
        + pad * 2.0;
    let natural_h = up(panel_h);
    let h = if h_max > 0.0 {
        up(panel_h).min(h_max)
    } else {
        panel_h
    };
    let h = match page_size {
        Some((_, ph)) if h_max > 0.0 => h.max(ph.min(h_max)),
        Some((_, ph)) => h.max(ph),
        None => h,
    };
    let h = fixed.map_or(h, |client| client.h);
    let (x, y) = match origin {
        _ if fixed.is_some() => fixed.map_or((0.0, 0.0), |client| (client.x, client.y)),
        Some(origin) => crate::modal_position::clamp_origin(origin, (w, h), &l.window, title_h),
        None => {
            // The panel is centred on the **terminal band** — the area right of the
            // sidebar, below the tab strip — in **both** directions, and clamped so it
            // never leaves the band.
            //
            // The band and not the **window**: a panel centred on the window
            // in a window with a sidebar is drawn **over the sidebar** — and
            // the sidebar is the list of hosts a person is reading, not the
            // surface the question belongs to. The band is where the shell
            // runs and where every page is drawn.
            //
            // The rule is **one** function ([`crate::modal_position::centred_on_band`]),
            // so the painter and the hit map cannot disagree about where the
            // panel is: they both read the geometry this returns.
            crate::modal_position::centred_on_band(&l.terminal, &l.window, (w, h), title_h)
        }
    };
    // The **foot's** bands: the foot stands at the panel's bottom, under its
    // rule, and the **note** — when there is one — stands in it.
    //
    // The note is on the foot's **first line** (the line the buttons' first
    // line is on) and **left-aligned**; and when the buttons need that room the
    // note stands on a line of its own **above** them, and the foot grows by
    // one line to hold it.
    let footer = foot.map(|_| {
        let f = footer_of(foot_h);
        Band::at(x, y + h - f, w, f)
    });
    let foot_band = footer.map(|footer| {
        Band::at(
            x + pad + panel.toggle_w,
            footer.y + (footer.h - foot_h) * 0.5,
            (w - pad * 2.0 - panel.toggle_w).max(0.0),
            foot_h,
        )
    });
    // The **buttons'** band: the lower part of the foot's band.
    let foot_buttons_band = foot_band.map(|band| {
        Band::at(
            band.x,
            band.y + (band.h - foot_buttons_h),
            band.w,
            foot_buttons_h,
        )
    });
    let foot_note_band = match (&note, foot_band, foot_buttons_band) {
        (Some(_), Some(foot), Some(buttons)) => {
            // The note is on the **first line** of the foot: the line the
            // buttons' first line is on — unless the note stands on a line of
            // its own, and then it is the foot's **top** line.
            let own_line = foot.h > buttons.h;
            if own_line {
                Some(Band::at(foot.x, foot.y, foot.w, row_h))
            } else {
                Some(Band::at(foot.x, foot.y, foot.w, foot.h))
            }
        }
        // A panel with **no foot** keeps the note in its **last line** — the
        // line the body reserved for it, below the last visible row and above
        // the pinned footer.
        (Some(_), None, None) => {
            let pinned_h = pinned_lines as f32 * row_h;
            Some(Band::at(
                x + pad,
                y + h - pad - pinned_h - row_h,
                (w - pad * 2.0).max(0.0),
                row_h,
            ))
        }
        _ => None,
    };
    let mut geometry = PanelGeometry {
        band: Band::at(x, y, w, h),
        title_body_h,
        natural_h,
        visible,
        row_lines,
        row_heights,
        row_gaps,
        trailing_rows: rows.iter().map(is_trailing_row).collect(),
        rows: rows.to_vec(),
        two_column_choices,
        right_column_rows: rows
            .iter()
            .map(|row| {
                matches!(
                    row,
                    crate::modal::ModalRow::ChoiceColumn { right: true, .. }
                )
            })
            .collect(),
        choice_column_rows: rows
            .iter()
            .map(|row| matches!(row, crate::modal::ModalRow::ChoiceColumn { .. }))
            .collect(),
        column_slots: column_slots(rows),
        choice_columns: column_slots(rows)
            .into_iter()
            .max()
            .map_or(2, |most| (most + 1).max(2)),
        scroll: from,
        page_lines: used,
        pinned,
        foot,
        foot_h,
        foot_buttons_h,
        foot_note: note,
        foot_note_band,
        // The **foot's rule**: a **one** pixel `divider` line on the foot's top
        // edge.
        //
        // The rule stands **half a pad above** the foot: on the foot's top edge
        // it ran along the buttons' own top, so the line and the buttons
        // touched.
        foot_rule: footer.map(|footer| Band::at(footer.x, footer.y, footer.w, tokens.hairline)),
        footer,
        foot_band,
        help_band: Band::at(x, y, 0.0, 0.0),
        status_band: None,
        frame,
        nav_row,
        rail_w,
    };
    // The help toggle: left of the close control in a sheet's title bar. A window
    // frame has no close and no title-bar toggle.
    if let Some(footer) = geometry.footer {
        // With a footer the toggle stands at its left.
        let side = crate::design::tokens(cfg).control_h;
        geometry.help_band = Band::at(
            footer.x + pad,
            footer.y + (footer.h - side) * 0.5,
            side,
            side,
        );
    } else if fixed.is_none() {
        let title = modal_title_band(&geometry, cfg, m);
        let side = title.h.min(title.w);
        geometry.help_band = Band::at(title.x + title.w - side * 2.0, title.y, side, side);
    }
    geometry
}

/// The panel's own values, shared by the questions about it.
///
/// The panel's geometry is asked as several questions — its width, the room it
/// may take, the lines of its rows — and every question needs the same handful
/// of values. They are one struct, so that no question takes eight arguments.
struct PanelMeasure<'a, 'f> {
    /// The window's layout.
    l: &'a Layout,
    /// The chrome's own configuration.
    cfg: &'a ChromeConfig,
    /// The measurer of the body's face.
    m: &'a Measurer<'f>,
    /// The measurer of the **title's** face — the title is measured with its own
    /// level's face, and its height is one title row, not a body line.
    title_m: Measurer<'f>,
    /// The panel's title.
    title: &'a str,
    /// The panel's rows.
    rows: &'a [crate::modal::ModalRow],
    /// Whether the help panel is showing.
    help_visible: bool,
    /// The width the panel may take inside the terminal band.
    inner_w: f32,
    /// The panel's padding.
    pad: f32,
    /// The height of **one line** of the panel.
    row_h: f32,
    /// The height of the title's own row.
    title_h: f32,
    /// The title bar's height and the gap below it.
    title_body_h: f32,
    /// The client band of a window frame: the panel is exactly this band.
    fixed: Option<Band>,
    /// The room the footer's help toggle takes at the left (square and gap).
    toggle_w: f32,
}

/// The footer's help toggle: a square as tall as a control, and the gap after it.
/// The footer's height: 72 px under a confirmation, 64 px under everything else.
fn footer_height(cfg: &ChromeConfig, kind: crate::modal::PanelKind) -> f32 {
    let metrics = crate::design::tokens(cfg).metrics;
    if kind == crate::modal::PanelKind::Confirm {
        metrics.footer_h_confirm
    } else {
        metrics.footer_h
    }
}

/// The height the footer strip and the padding below the body take.
pub(super) fn footer_reserve(cfg: &ChromeConfig, kind: crate::modal::PanelKind) -> f32 {
    footer_height(cfg, kind) + crate::design::tokens(cfg).spacing.md + modal_pad(cfg)
}

/// The width the foot's buttons need on **one** line, with the help toggle and
/// the panel's padding: what a dialog window must open at (up to 90 % of the
/// work area) so that Cancel never wraps alone onto a second line.
pub(super) fn foot_natural_w(
    m: &Measurer,
    cfg: &ChromeConfig,
    rows: &[crate::modal::ModalRow],
) -> f32 {
    let Some(f) = foot_index(rows) else {
        return 0.0;
    };
    let m = modal_measurer(m, cfg);
    let tokens = crate::look::FormTokens::from(cfg);
    let buttons = foot_buttons(rows, f);
    buttons
        .iter()
        .map(|b| (m.width(&b.label) + tokens.button_pad * 2.0).max(tokens.button_min_w))
        .sum::<f32>()
        + tokens.button_gap * buttons.len().saturating_sub(1) as f32
        + footer_toggle_w(cfg)
        + modal_pad(cfg) * 2.0
}

fn footer_toggle_w(cfg: &ChromeConfig) -> f32 {
    let t = crate::design::tokens(cfg);
    t.control_h + t.spacing.sm
}

/// The **foot's** own facts, and where the scrolling body ends.
struct ModalFoot {
    /// Where the scrolling rows stop.
    body_end: usize,
    /// The first row that is shown.
    from: usize,
    /// The width the rows are drawn in.
    inner_panel_w: f32,
    /// Whether the panel has a foot of buttons.
    has_foot: bool,
    /// The foot's row, if the panel has one.
    foot: Option<usize>,
    /// The foot's buttons' own height.
    foot_buttons_h: f32,
}

/// The width the panel **asks** for, and whether it wants choice columns.
///
/// ## The **title counts**
///
/// A panel wide enough for its rows and half a title is a panel whose own name
/// is the thing that gets cut, and the first thing a reader looks for. The
/// icon's width is added by the painter, so it is added here too.
fn modal_preferred_width(panel: &PanelMeasure<'_, '_>) -> (f32, bool) {
    // A labelled row stands in **two columns**: the label column (168 px at
    // least) and then the value. The panel holds the column and the value.
    let columns = input_label_columns(panel.rows, panel.m, panel.inner_w, panel.cfg);
    let in_two_columns = |i: usize, row: &crate::modal::ModalRow| -> f32 {
        use crate::modal::ModalRow;
        let column = columns.get(i).copied().unwrap_or(0.0);
        if column <= 0.0 {
            return 0.0;
        }
        let value = match row {
            ModalRow::Input { label, .. }
            | ModalRow::Select { label, .. }
            | ModalRow::Labelled { label, .. } => {
                row_drawn_width(row, panel.m, panel.cfg) - panel.m.width(label) - MODAL_VALUE_GAP
            }
            ModalRow::Choice { label, .. } if is_plain_choice(row) => {
                check_side(panel.cfg) + check_gap(panel.cfg) + panel.m.width(label)
            }
            _ => return 0.0,
        };
        column + value
    };
    let text_w = panel
        .rows
        .iter()
        .enumerate()
        .map(|(i, r)| {
            row_drawn_width(r, panel.m, panel.cfg)
                + path_row_extra(r, panel.rows.get(i + 1), panel.m, panel.cfg)
        })
        .chain(std::iter::once(choice_table_width(
            panel.rows, panel.m, panel.cfg,
        )))
        .chain(
            panel
                .rows
                .iter()
                .enumerate()
                .map(|(i, r)| in_two_columns(i, r)),
        )
        .chain(std::iter::once(
            panel.title_m.width(panel.title)
                + panel.cfg.small_icon_px
                + panel.pad
                + panel.title_h * 2.0
                + panel.pad,
        ))
        .fold(0.0f32, f32::max)
        .min(panel.inner_w);
    let mut preferred_w = (text_w + panel.pad * 2.0)
        .max(foot_one_line_w(panel).min(panel.inner_w + panel.pad * 2.0))
        .max(0.0);
    let wants_choice_columns = panel.rows.iter().any(|row| {
        matches!(
            row,
            crate::modal::ModalRow::ChoiceColumn { right: true, .. }
        )
    });
    if wants_choice_columns {
        preferred_w = preferred_w.max(modal_width_at_96(panel.cfg, MODAL_TWO_COLUMN_CHOICES_PX_96));
    }
    (preferred_w, wants_choice_columns)
}

/// The room the panel may take, and the **lines** that fit in it.
///
/// ## The room the panel may take in the terminal band
///
/// A **pop-up** is a floating panel over the terminal band, and it is centred
/// there, so its height is capped at the band's height less the 24 px margin.
/// Its body scrolls above that cap and the foot carries the visible-row note.
///
/// The panel's padding is **inside** the panel, so the padding is paid out of the
/// body once and not out of the band twice.
///
/// Host Details is the one form that gained an inline chip editor: keep its
/// complete Basic tab visible at the minimum supported window size while
/// retaining the panel's internal padding. The compact spacing is still a
/// visible gap between controls; the other popups keep the standard margin.
///
/// ## The note's line is reserved **before** the rows are counted
///
/// The `rows 12–27 of 34` note is drawn at the **bottom** of the panel, in a line
/// of its own. A row counted without that line is a row that reaches the note's
/// line, and the note is drawn over it — the position line and the last row of
/// the panel share one line of pixels, and the reader sees both.
///
/// It was `floor((max_h - title_h) / lh)`, which paid for the title and for
/// **one** side's padding and for the note not at all, so the count was a row too
/// high. The 2 px padding hid it — the arithmetic came out within half a pixel of
/// right — and the grid's own padding (8 px) did not: the panel then drew 15 of
/// the 16 rows it had said would fit, and drew the note over the fifteenth.
///
/// The count is also the panel's **height**, so it is the same number either
/// way: the panel is exactly as tall as the rows it shows, and the note has a
/// line.
fn modal_panel_room(panel: &PanelMeasure<'_, '_>) -> (bool, f32, usize) {
    let compact_tags = panel
        .rows
        .iter()
        .any(|row| matches!(row, crate::modal::ModalRow::Tags { .. }));
    // A popup grows to its content's height up to the terminal band's height less
    // this margin (8 px, `spacing.sm`), and scrolls above that.
    let max_h_margin = crate::design::tokens(panel.cfg).spacing.sm;
    let max_h = match panel.fixed {
        Some(client) => client.h,
        None => (panel.l.terminal.h - max_h_margin).max(0.0),
    };
    // The room the panel.rows have, once the panel's **own** padding and its title are paid
    // for. `max_h` is the panel's height inside the terminal band; the panel's interior
    // is smaller than that by its padding at the top and at the bottom.
    let body_h = (max_h - panel.title_body_h - panel.pad * 2.0).max(0.0);
    let fit_lines = (body_h / panel.row_h).floor() as usize;
    (compact_tags, max_h, fit_lines)
}

/// Whether a **form** stacks its rows, and the **control column's** width.
///
/// A **stacked** row is **two** lines tall: a panel with **groups** is a
/// **form**, and a panel too narrow for a label column and a field puts the
/// field **under** its label — on the row's **second** line.
///
/// The **control column's** width — the width a **help line** and a
/// **labelled** row's value wrap to — is the panel's own width when the panel
/// is not a form, and the form's control column when it is.
fn modal_stacked_form(panel: &PanelMeasure<'_, '_>, inner_panel_w: f32) -> (bool, f32) {
    let label_columns = input_label_columns(panel.rows, panel.m, inner_panel_w, panel.cfg);
    let form = panel
        .rows
        .iter()
        .any(|row| matches!(row, crate::modal::ModalRow::Group(_)));
    // A form's columns are the form page's own, the ones the painter and the hit map
    // use: one answer to "does this form stack".
    if form {
        let columns = crate::form_page::form_columns(
            inner_panel_w,
            crate::form_page::form_label_column(panel.rows, panel.m, panel.cfg),
            panel.cfg,
        );
        let help_width = if columns.stacked {
            inner_panel_w
        } else {
            (inner_panel_w - columns.label_col).max(0.0)
        };
        return (columns.stacked, help_width);
    }
    let stacked = false;
    // A help line stands at the value column of any panel that has a label column
    //, a form or not.
    let help_width = if stacked {
        inner_panel_w
    } else {
        (inner_panel_w - label_columns.iter().copied().fold(0.0f32, f32::max)).max(0.0)
    };
    (stacked, help_width)
}

/// The foot's own height is the lines of buttons it holds and the eight pixels
/// between them.
fn modal_foot_heights(
    panel: &PanelMeasure<'_, '_>,
    foot: Option<usize>,
    inner_panel_w: f32,
) -> (usize, f32, f32) {
    let foot_button_lines: usize = foot.map_or(0, |f| {
        button_lines(
            panel.m,
            panel.cfg,
            foot_buttons(panel.rows, f),
            inner_panel_w,
        )
    });
    let foot_buttons_h = buttons_height(panel.cfg, foot_button_lines);
    let foot_extra = if foot.is_some() {
        foot_extra_h(panel.cfg)
    } else {
        0.0
    };
    (foot_button_lines, foot_buttons_h, foot_extra)
}

/// The **pinned footer**, the **foot**, and where the scrolling body ends.
///
/// The rows after a `Pin` marker are **not** part of the scrolling body: they
/// are always drawn at the panel's bottom, and their lines are paid for before
/// the body's. `body_end` is where the scrolling rows stop.
///
/// The **foot** — the panel's last row of buttons — is **not** part of the
/// scrolling body either: it stands under a rule of its own with its own
/// padding, and its room is paid for **before** the body's, exactly like the
/// pinned footer's.
fn modal_pin_and_foot(panel: &PanelMeasure<'_, '_>) -> (Option<usize>, Option<usize>, usize) {
    let pin = pin_index(panel.rows);
    let foot = foot_index(panel.rows);
    let body_end = pin.unwrap_or(foot.unwrap_or(panel.rows.len()));
    (pin, foot, body_end)
}

/// The panel's **width**, in the window's own grid.
///
/// ## Why the width comes **before** the rows are counted
///
/// Because a row of **buttons** is as tall as the **lines of buttons** it needs, and
/// the number of lines is a function of the width the row has: a foot that does not
/// fit one line wraps onto a second one, and the row is as tall as the two lines and
/// the eight pixels between them.
///
/// The width does **not** depend on the rows' heights.
///
/// ## The panel is a shape the window's grid can hold
///
/// The panel's corner and its size are whole numbers of `ui.spacing_unit`, so a
/// panel lands on the same rhythm as the bands around it instead of half a pixel
/// off it.
///
/// The arithmetic is four rules, and the order matters:
///
/// * the **width** goes **up** to the grid (`ceil`), because a panel narrower than
///   its own text would cut the title — the first thing a reader looks for;
/// * The widest row still contributes (`preferred_w`) but no longer decides alone — a
///   dialog of four short rows used to be as narrow as those rows, which is what F4
///   names;
/// * the **height** goes **up** to the grid as well, and if that does not fit in
///   the terminal band a **row is dropped** rather than the panel drawn off the
///   grid: a panel that is one row shorter is a smaller claim, and a panel whose
///   height is not a multiple of the unit is a shape the grid does not have;
/// * the **position** is the dragged origin clamped to the window, or the centred one
///   rounded to the grid. The drag's own steps are **not** rounded: a panel that
///   snapped under the hand would stutter.
///
/// A window too small to hold even one row on the grid keeps its own size, and
/// the panel is clipped — a window that cannot hold a panel is not a window this
/// rule can improve.
///
/// It also answers the **tabbed** panel's size (the property-sheet rule): a
/// tabbed panel is as large as its largest tab, because it is centred and a size
/// that followed the tab moved the strip.
/// The width of the foot's buttons on one line, with the panel's padding.
fn foot_one_line_w(panel: &PanelMeasure<'_, '_>) -> f32 {
    modal_pin_and_foot(panel).1.map_or(0.0, |f| {
        let tokens = crate::look::FormTokens::from(panel.cfg);
        let buttons = foot_buttons(panel.rows, f);
        buttons
            .iter()
            .map(|b| (panel.m.width(&b.label) + tokens.button_pad * 2.0).max(tokens.button_min_w))
            .sum::<f32>()
            + tokens.button_gap * buttons.len().saturating_sub(1) as f32
            + panel.toggle_w
            + panel.pad * 2.0
    })
}

fn modal_panel_width(
    panel: &PanelMeasure<'_, '_>,
    preferred_w: f32,
    wants_choice_columns: bool,
) -> (f32, bool, Option<(f32, f32)>) {
    if let Some(client) = panel.fixed {
        // The window's client band is the panel: nothing to measure.
        let two = wants_choice_columns
            && client.w >= modal_width_at_96(panel.cfg, MODAL_TWO_COLUMN_CHOICES_PX_96);
        return (client.w, two, None);
    }
    let unit = panel.cfg.spacing_unit.max(1.0);
    let up = |v: f32| (v / unit).ceil() * unit;
    let down = |v: f32| (v / unit).floor() * unit;
    let w_max = down(panel.l.window.w);
    let min_w = up(modal_min_w(panel.cfg));
    // The form cap yields to a foot that would otherwise wrap: the buttons of
    // one command line stand on one line while the window has the room (the
    // button width is 96 px at least, which wraps five Serbian buttons at 640).
    let foot_w = foot_one_line_w(panel);
    let max_w = down(modal_max_w_for(panel.cfg, panel.rows, panel.l.window.w).max(up(foot_w)))
        .min(down(panel.l.window.w));
    let preferred_w = up(preferred_w);
    let w = if max_w > 0.0 {
        preferred_w.max(min_w).min(max_w)
    } else {
        preferred_w
    };
    let w = if w_max > 0.0 { w.min(w_max) } else { w };
    // A table dialog a person has dragged to a width keeps it.
    let is_table = panel
        .rows
        .iter()
        .any(|row| matches!(row, crate::modal::ModalRow::ColumnHeader(_)));
    let w = match (is_table, table_width()) {
        (true, Some(dragged)) => {
            let top = if w_max > 0.0 { w_max } else { dragged };
            dragged.clamp(min_w.min(top), top)
        }
        _ => w,
    };
    // A **tabbed** panel is as large as its largest tab (the property-sheet
    // rule): it is centred, so a size that followed the tab moved the strip.
    let page_size = panel
        .rows
        .iter()
        .find_map(|row| match row {
            crate::modal::ModalRow::Tabs { pages, .. } if !pages.is_empty() => Some(pages),
            _ => None,
        })
        .map(|pages| {
            pages.iter().fold((0.0f32, 0.0f32), |(pw, ph), page| {
                let g = modal_geometry_with_help(
                    panel.l,
                    panel.cfg,
                    panel.m,
                    panel.title,
                    page,
                    0,
                    None,
                    panel.help_visible,
                );
                (pw.max(g.band.w), ph.max(g.band.h))
            })
        });
    let w = match page_size {
        Some((pw, _)) if w_max > 0.0 => w.max(pw).min(w_max),
        Some((pw, _)) => w.max(pw),
        None => w,
    };
    let two_column_choices =
        wants_choice_columns && w >= modal_width_at_96(panel.cfg, MODAL_TWO_COLUMN_CHOICES_PX_96);
    (w, two_column_choices, page_size)
}

/// The rows' **lines** — how many lines each row takes.
///
/// The rows are counted in **lines**, and not in rows: a list row is taller
/// than one line, and a panel that counted rows would draw the rows after it
/// **over** it. The lines of the page are the rows' own heights, summed — and a
/// row that does **not** fit whole is not drawn at all, because a half-drawn
/// list is a list whose items are cut in half.
///
/// A **stacked** row is **two** lines tall: a panel with **groups** is a
/// **form**, and a panel too narrow for a label column and a field puts the
/// field **under** its label — on the row's **second** line.
fn modal_row_lines(
    panel: &PanelMeasure<'_, '_>,
    inner_panel_w: f32,
    help_width: f32,
    stacked: bool,
    two_column_choices: bool,
) -> Vec<usize> {
    let mut row_lines: Vec<usize> = modal_row_lines_with_foot_in(
        panel.rows,
        panel.m,
        panel.cfg,
        inner_panel_w,
        inner_panel_w,
        help_width,
    )
    .into_iter()
    .enumerate()
    .map(|(index, lines)| {
        if !stacked {
            return lines;
        }
        match panel.rows.get(index) {
            Some(crate::modal::ModalRow::Input { .. })
            | Some(crate::modal::ModalRow::Secret { .. })
            | Some(crate::modal::ModalRow::Select { .. }) => lines.max(2),
            // A **labelled** row puts its **value under its label**, so
            // the label's own line is added to the value's lines.
            Some(crate::modal::ModalRow::Labelled { .. }) => lines + 1,
            _ => lines,
        }
    })
    .collect();
    // The inline action buttons of a form stand in the value column, so they wrap there.
    if panel
        .rows
        .iter()
        .any(|row| matches!(row, crate::modal::ModalRow::Group(_)))
        && !stacked
    {
        let foot = foot_index(panel.rows);
        for (index, row) in panel.rows.iter().enumerate() {
            if let crate::modal::ModalRow::Buttons { buttons, .. } = row {
                if Some(index) != foot && !is_trailing_row(row) {
                    row_lines[index] = super::modal_draw::buttons_row_band_lines(
                        panel.m, panel.cfg, buttons, help_width,
                    );
                }
            }
        }
    }
    if two_column_choices {
        for (index, row) in panel.rows.iter().enumerate() {
            if matches!(
                row,
                crate::modal::ModalRow::ChoiceColumn { right: true, .. }
            ) {
                row_lines[index] = 0;
            }
        }
    }
    if !panel.help_visible {
        for (index, row) in panel.rows.iter().enumerate() {
            if matches!(
                row,
                crate::modal::ModalRow::Help(_) | crate::modal::ModalRow::Disclosure { .. }
            ) {
                row_lines[index] = 0;
            }
        }
    }
    row_lines
}

/// The rows' **heights**, in pixels.
///
/// The line count is the scroll budget, but rows such as Help and Disclosure
/// have a smaller exact pixel height — and the panel sums the same heights its
/// row bands use, or the foot is pushed below the content.
fn modal_row_heights(
    panel: &PanelMeasure<'_, '_>,
    row_lines: &[usize],
    two_column_choices: bool,
    help_width: f32,
    (rows_w, full_w, nav_row): (f32, f32, Option<usize>),
) -> Vec<f32> {
    panel
        .rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            if row_lines[index] == 0
                || two_column_choices
                    && matches!(
                        row,
                        crate::modal::ModalRow::ChoiceColumn { right: true, .. }
                    )
            {
                0.0
            } else if is_trailing_row(row) {
                // The **trailing** button shares the row above it: it takes no
                // height of its own.
                0.0
            } else if let crate::modal::ModalRow::Help(text) = row {
                wrap_modal_help(panel.m, panel.cfg, text, help_width)
                    .len()
                    .max(1) as f32
                    * crate::design::tokens(panel.cfg).type_size.secondary_line
            } else if matches!(
                row,
                crate::modal::ModalRow::Group(_) | crate::modal::ModalRow::Heading(_)
            ) && active_dialog_frame().0.client().is_some()
            {
                // One section header in every window. The in-window
                // sheet keeps its one-line row (the popup rule: no scroll at
                // 1169x635); its title is drawn bottom-up and reaches into the
                // row gap above.
                super::pages::section_header_h(panel.cfg, panel.m)
            } else if let crate::modal::ModalRow::InfoBar { text, .. } = row {
                // As tall as its text and its padding, not a whole
                // number of rows.
                let tokens = crate::design::tokens(panel.cfg);
                let width = if nav_row.is_some_and(|nav| index < nav) {
                    full_w
                } else {
                    rows_w
                };
                let room = (width
                    - 2.0 * tokens.metrics.infobar_pad_h
                    - INFOBAR_ICON_W * panel.cfg.scale)
                    .max(0.0);
                wrap_row_text(panel.m, text, room).len().max(1) as f32 * tokens.type_size.body_line
                    + 2.0 * tokens.metrics.infobar_pad_v
            } else if matches!(row, crate::modal::ModalRow::Detail(_)) {
                // A table row's second line is one **help-sized** line, so a
                // key and its badges are two lines and not two full rows.
                crate::design::tokens(panel.cfg).type_size.secondary_line
            } else if let crate::modal::ModalRow::Disclosure {
                content, expanded, ..
            } = row
            {
                let lines = 1 + if *expanded {
                    content
                        .iter()
                        .map(|line| {
                            wrap_modal_help(panel.m, panel.cfg, line, help_width)
                                .len()
                                .max(1)
                        })
                        .sum::<usize>()
                } else {
                    0
                };
                lines as f32 * crate::design::tokens(panel.cfg).type_size.secondary_line
            } else if matches!(row, crate::modal::ModalRow::Input { field, .. } if field.is_multiline())
            {
                match row {
                    crate::modal::ModalRow::Input { field, .. } => {
                        multiline_h(panel.cfg, field.rows())
                    }
                    _ => unreachable!(),
                }
            } else if let crate::modal::ModalRow::List {
                visible, items, ..
            } = row
            {
                let shown = if active_dialog_frame().0.client().is_some() {
                    (*visible).max(1)
                } else {
                    (*visible).min(items.len().max(1)).max(1)
                };
                shown as f32 * (panel.m.px * 1.85).round()
            } else if matches!(
                row,
                crate::modal::ModalRow::ChoiceColumn { lead, .. } if !lead.is_empty()
            ) {
                // A line of the permission grid is a **form row**: the same
                // pitch as the field row under it (32 px at the shipped size).
                crate::look::FormTokens::from(panel.cfg).button_h
            } else if matches!(
                row,
                crate::modal::ModalRow::Choice { label, .. }
                    if label.contains(crate::modal::CELL_SEPARATOR)
            ) {
                // A **table row** is a list item's height: the focus ring stands
                // in the gap round the text, not on its glyphs.
                list_item_h(panel.m)
            } else if matches!(
                row,
                crate::modal::ModalRow::Input { .. }
                    | crate::modal::ModalRow::Secret { .. }
                    | crate::modal::ModalRow::Select { .. }
            ) {
                // A **field's** row is as tall as the **field**: the control
                // fills its row and the air below it is the row's gap.
                //
                // It used to be the type scale's row height (32 px at the
                // shipped settings) — six pixels of air around a 26 px
                // control, so a form carried a row more than the panel could
                // hold and scrolled. The rows are measured
                // as a 26 px field with an 8 px gap, and the popup
                // rules forbid a scroll at 1169x635.
                crate::look::FormTokens::from(panel.cfg).button_h
            } else {
                panel.row_h * row_lines[index] as f32
            }
        })
        .collect::<Vec<_>>()
}

/// The **gaps** between the rows, in pixels.
///
/// The gap is the type scale's own row gap, except where a row stands alone
/// (a **tag** row keeps a compact gap) or where the next row opens a **group**
/// (a group gets the extra air that says it begins).
fn modal_row_gaps(
    panel: &PanelMeasure<'_, '_>,
    row_lines: &[usize],
    two_column_choices: bool,
    compact_tags: bool,
) -> Vec<f32> {
    panel
        .rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let lead = if panel.rows.get(index + 1).is_some_and(|row| {
                matches!(row, crate::modal::ModalRow::Group(_))
                    || matches!(row, crate::modal::ModalRow::Heading(_))
                        && active_dialog_frame().0.client().is_some()
            }) {
                // 24 px above a section header in a window: the
                // row gap already counted is part of it. The in-window
                // sheet keeps its tighter lead so that the popup rule
                // (no scroll at 1169x635) still holds for the tunnel form.
                if active_dialog_frame().0.client().is_some() {
                    (crate::design::tokens(panel.cfg).metrics.section_gap
                        - modal_row_gap(panel.cfg))
                    .max(0.0)
                } else {
                    crate::design::tokens(panel.cfg).metrics.group_lead
                }
            } else {
                0.0
            };
            if is_trailing_row(row) {
                // A trailing button shares the row above it, but the air
                // before a section header is still due after it.
                lead
            } else if row_lines[index] == 0 {
                0.0
            } else {
                (if two_column_choices
                    && matches!(
                        panel.rows.get(index),
                        Some(crate::modal::ModalRow::ChoiceColumn { right: false, .. })
                    )
                    && matches!(
                        panel.rows.get(index + 1),
                        Some(crate::modal::ModalRow::ChoiceColumn { right: true, .. })
                    )
                {
                    0.0
                } else {
                    if compact_tags {
                        crate::design::tokens(panel.cfg).spacing.xs
                    } else {
                        modal_row_gap(panel.cfg)
                    }
                }) + lead
            }
        })
        .collect::<Vec<_>>()
}

/// The **note** of a page, the **foot's** height and the note's own line.
///
/// ## Why they are settled together
///
/// The note's presence and the foot's height are **one** fact: the note needs
/// a line of its own exactly when the buttons and the note do not fit side by
/// side, and the foot's height is the buttons' height **plus** that line. So
/// they are settled together, and the settling **converges**: the note appears
/// (and the foot grows) as the panel gives a row back to the foot.
///
/// ## Why the note is for a **list** and not for a form
///
/// A form that scrolls is a form that broke a rule (the popup rules forbid a
/// scroll at 1169x635), and a counter over such a form reads like debug text:
/// "rows 1-8 of 11" says what the program knows, not what the person needs. A
/// long **list** is different: there the person needs to know where they are,
/// and the list's own scrollbar cannot say it.
///
/// The note counts the **body's** rows and not the panel's: the foot is not a
/// row a person scrolls to, and a panel whose body fits says nothing. That is
/// what the old note got wrong — it counted the foot, so every panel with a
/// foot said "rows 1–1 of 2" over its own body.
fn modal_note_and_foot(
    panel: &PanelMeasure<'_, '_>,
    foot_facts: &ModalFoot,
    visible: usize,
) -> (Option<String>, f32, f32) {
    // The width the note and the buttons need **side by side**: the note's own
    // width and the **first line** of the foot's buttons.
    let buttons_first_line_w: f32 = foot_facts.foot.map_or(0.0, |f| {
        let lines = button_pack_lines(
            panel.m,
            panel.cfg,
            foot_buttons(panel.rows, f),
            foot_facts.inner_panel_w,
        );
        lines
            .first()
            .map(|line| {
                let tokens = crate::look::FormTokens::from(panel.cfg);
                line.iter()
                    .map(|index| {
                        let b = &foot_buttons(panel.rows, f)[*index];
                        (panel.m.width(&b.label) + tokens.button_pad * 2.0).max(tokens.button_min_w)
                    })
                    .sum::<f32>()
                    + tokens.button_gap * line.len().saturating_sub(1) as f32
            })
            .unwrap_or(0.0)
    });
    let tokens = crate::look::FormTokens::from(panel.cfg);
    // The note is for a **list** — and not for a form.
    let body_has_a_list = panel.rows[..foot_facts.body_end]
        .iter()
        .any(|row| matches!(row, crate::modal::ModalRow::List { .. }));
    let note = if body_has_a_list && foot_facts.from + visible < foot_facts.body_end {
        modal_scroll_note(foot_facts.from, visible, foot_facts.body_end)
    } else {
        None
    };
    // Whether the note needs a line of its own: the buttons and the note do
    // **not** fit side by side in the foot's own width.
    let note_needs_its_own_line = |text: &str| -> bool {
        let note_w = panel.m.width(text);
        note_w + tokens.button_gap + buttons_first_line_w > foot_facts.inner_panel_w
    };
    // The foot's height: the buttons' height, and the note's own line when the
    // note needs one.
    let foot_h = match &note {
        Some(text) if note_needs_its_own_line(text) => foot_facts.foot_buttons_h + panel.row_h,
        _ => foot_facts.foot_buttons_h,
    };
    // A panel with **no foot** keeps the note in its **last line**, and that
    // line is a line of the panel's height.
    let body_note_line = if foot_facts.has_foot {
        0.0
    } else if note.is_some() {
        panel.row_h
    } else {
        0.0
    };
    (note, foot_h, body_note_line)
}

/// How wide the painter will actually **draw** this row.
///
/// ## Why a buttons row is not measured by its own text
///
/// [`crate::modal::ModalRow::text`] prints a buttons row as `[Selected]   Next   …` —
/// the labels and the gaps, and nothing else. What gets drawn is
/// [`modal_button_bands`]: every label **plus `MODAL_BUTTON_PAD` on both sides**, plus a
/// [`MODAL_BUTTON_GAP`] between. Measuring one and drawing the other makes a panel that
/// fits its own text drop the **last** button, because [`modal_button_bands`] stops at
/// the first plate that does not fit.
///
/// That is not a hypothetical: it is what
/// `tests/look.rs::a_buttons_row_draws_the_accent_ring_on_the_selected_button_and_no_other`
/// found while being written. A three-button row measured 259 px, was drawn at 259 px plus
/// 3 x 20 px of padding and 2 x 8 px of gaps, and **"Cancel" was not on the screen**.
///
/// The two numbers must come from the same composition, so the painter's composition is the
/// one that is measured. The room a **path** row asks for beyond [`row_drawn_width`].
///
/// A path is read by its two ends, and a field the width of an empty value
/// shows neither: so a path input asks for [`PATH_FIELD_CHARS`] digits of
/// field, and a path input with a **trailing** *Browse…* also asks for the
/// button and its gap, because the button shares the field's row. The panel
/// is still held to its maximum, so this widens a narrow dialog and never
/// pushes one off the window.
fn path_row_extra(
    row: &crate::modal::ModalRow,
    next: Option<&crate::modal::ModalRow>,
    m: &Measurer,
    cfg: &ChromeConfig,
) -> f32 {
    let crate::modal::ModalRow::Input { key, label, field } = row else {
        return 0.0;
    };
    if crate::control_width::kind_for_dialog_key(key)
        != Some(crate::control_width::ControlKind::Path)
    {
        return 0.0;
    }
    let pad = cfg.density.pad_px(cfg.spacing_unit);
    let field_w = m.width("0") * PATH_FIELD_CHARS + 2.0 * pad;
    let drawn = m.width(&field.display()).max(m.px * MODAL_FIELD_MIN_EM);
    let mut extra = (field_w - drawn).max(0.0);
    if let Some(crate::modal::ModalRow::Buttons { buttons, .. }) =
        next.filter(|n| is_trailing_row(n))
    {
        let tokens = crate::look::FormTokens::from(cfg);
        let label_w = buttons.first().map_or(0.0, |b| m.width(&b.label));
        extra += (label_w + tokens.button_pad * 2.0).max(tokens.button_min_w) + tokens.button_gap;
    }
    let _ = label;
    extra
}

/// How many digits wide a dialog's **path** field is asked to be.
use crate::design::fixed::PATH_FIELD_CHARS;

/// The width a monospace value takes, estimated at 0.62 em a character (the
/// measurer only knows the proportional face).
pub(super) fn mono_width(text: &str, m: &Measurer) -> f32 {
    text.chars().count() as f32 * m.px * 0.62
}

pub(super) fn row_drawn_width(
    row: &crate::modal::ModalRow,
    m: &Measurer,
    cfg: &ChromeConfig,
) -> f32 {
    match row {
        crate::modal::ModalRow::Code(text) => mono_width(text, m).max(m.width(text)),
        crate::modal::ModalRow::GroupAction { heading, label, .. } => {
            m.width(heading) + m.width(label) + crate::design::tokens(cfg).spacing.xxl
        }
        crate::modal::ModalRow::ChoiceColumn { label, .. } => {
            check_side(cfg)
                + check_gap(cfg)
                + m.width(label)
                + crate::design::tokens(cfg).spacing.xl
        }
        crate::modal::ModalRow::Buttons { buttons, .. } => {
            let tokens = crate::look::FormTokens::from(cfg);
            buttons
                .iter()
                .map(|b| super::modal_draw::button_width(m, &tokens, b))
                .sum::<f32>()
                + buttons
                    .iter()
                    .skip(1)
                    .map(|b| {
                        if b.separated {
                            crate::design::tokens(cfg).spacing.xl
                        } else {
                            tokens.button_gap
                        }
                    })
                    .sum::<f32>()
        }
        // An **input** is its label, the gap, and a field **at least**
        // `MODAL_FIELD_MIN_EM` ems wide. The panel's own width no longer decides the
        // field's width.
        crate::modal::ModalRow::Input { label, field, .. } => {
            m.width(label)
                + MODAL_VALUE_GAP
                + m.width(&field.display()).max(m.px * MODAL_FIELD_MIN_EM)
        }
        // A **labelled** row is its label and its value in **two columns**, so
        // the panel is as wide as the two of them together.
        crate::modal::ModalRow::Labelled { label, value } => {
            m.width(label) + MODAL_VALUE_GAP + m.width(value)
        }
        // A **select** is measured by its **widest option**, never by the one that
        // happens to be chosen.
        //
        // A panel that measured the chosen option would be as wide as the longest
        // option today and as wide as the shortest one tomorrow, and the panel
        // would **reflow** as the person stepped through the list — the buttons
        // under the pointer would move, and a button that moves is a button that
        // is sometimes missed.
        crate::modal::ModalRow::Select { label, options, .. } => {
            let widest = options
                .iter()
                .map(|o| m.width(o.display()))
                .fold(0.0f32, f32::max);
            m.width(label) + MODAL_VALUE_GAP + select_group_width(cfg, widest)
        }
        // A **list** is measured by its **widest item**: the label and the detail
        // share the line, so the two are added, and the marker that marks the
        // chosen item is added too.
        //
        // A panel that measured the *chosen* item would be as wide as the longest
        // item today and as wide as the shortest one tomorrow, and the panel would
        // **reflow** as the person moved the selection — the buttons under the
        // pointer would move, and a button that moves is a button that is sometimes
        // missed. This is the select's rule, and the reason it is written down.
        //
        // ## The two columns are measured **apart**
        //
        // The label and the detail are **two columns**: the detail is
        // right-aligned, so the label column and the detail column have their own
        // widths, and the panel has to hold the **widest of each** — not the widest
        // *pair*. A panel sized to the widest pair is narrower than the two columns
        // together whenever the widest label and the widest detail are on
        // **different** rows, and the detail then runs into the frame's edge
        // (the *keybindings* panel's shortcut column).
        crate::modal::ModalRow::List { items, .. } => {
            let widest_label = items
                .iter()
                .map(|i| m.width(&i.label))
                .fold(0.0f32, f32::max);
            let widest_detail = items
                .iter()
                .map(|i| m.width(&i.detail))
                .fold(0.0f32, f32::max);
            widest_label
                + MODAL_VALUE_GAP
                + widest_detail
                + MODAL_LIST_MARKER_PX
                + MODAL_LIST_INSET
                + MODAL_LIST_FRAME_INSET * 2.0
        }
        _ => m.width(&row.text()),
    }
}

/// The width the table rows of a panel need: the check box, the widest cell
/// of every column and the gaps between them. Zero when there is no table.
pub(super) fn choice_table_width(
    rows: &[crate::modal::ModalRow],
    m: &Measurer,
    cfg: &ChromeConfig,
) -> f32 {
    let widths = choice_column_widths(rows, m);
    if widths.is_empty() {
        return 0.0;
    }
    // The check box and the gap beside it — the same two numbers
    // [`choice_cells_x`] adds, so the panel is wide enough for the cells its
    // rows draw.
    check_side(cfg)
        + check_gap(cfg)
        + super::modal_draw::TABLE_CELL_GAP * widths.len().saturating_sub(1) as f32
        + widths.iter().sum::<f32>()
}

/// The panel's rectangle, for the callers that only want that.
pub fn modal_panel(
    l: &Layout,
    cfg: &ChromeConfig,
    m: &Measurer,
    title: &str,
    rows: &[crate::modal::ModalRow],
    origin: Option<(f32, f32)>,
) -> Band {
    modal_geometry(l, cfg, m, title, rows, 0, origin).band
}

pub fn modal_panel_with_help(
    l: &Layout,
    cfg: &ChromeConfig,
    m: &Measurer,
    title: &str,
    rows: &[crate::modal::ModalRow],
    origin: Option<(f32, f32)>,
    help_visible: bool,
) -> Band {
    let m = &modal_measurer(m, cfg);
    modal_geometry_with_help(l, cfg, m, title, rows, 0, origin, help_visible).band
}

/// How many of the panel's rows fit in this window, for the scroll clamp.
///
/// ## The scroll is **not** known here
///
/// The window asks this before it scrolls, and the number of rows that fit depends on
/// **where the page starts** — a list row is taller than one line, so the page that
/// starts with it shows fewer rows than the page that starts with a line of text. This
/// answers for the page that starts at the **top**, which is the page the window opens
/// on, and the window's own scroll is the one place that can say better.
pub fn modal_rows_that_fit(
    l: &Layout,
    cfg: &ChromeConfig,
    m: &Measurer,
    title: &str,
    rows: &[crate::modal::ModalRow],
) -> usize {
    modal_geometry(l, cfg, m, title, rows, 0, None).visible
}

pub fn modal_rows_that_fit_with_help(
    l: &Layout,
    cfg: &ChromeConfig,
    m: &Measurer,
    title: &str,
    rows: &[crate::modal::ModalRow],
    help_visible: bool,
) -> usize {
    let m = &modal_measurer(m, cfg);
    modal_geometry_with_help(l, cfg, m, title, rows, 0, None, help_visible).visible
}

/// The **largest** scroll that still shows the panel's **last row**.
///
/// ## Why this is not `rows - rows_that_fit`
///
/// A page holds a number of **lines**, not a number of rows, and a panel whose rows are
/// of different heights shows a **different number of rows** depending on where the
/// page starts — so `rows - fits` is the answer only when every row is the same height.
/// With a tall row in the middle it stops the scroll **before** the last row, and the
/// rows after it can never be read.
///
/// The answer is the **smallest** scroll at which the last row is drawn: every smaller
/// scroll shows a page that ends before the panel's end, and every larger one shows a
/// page that is not full. A panel nothing is drawn of (a window never laid out) answers
/// `0`, which is "nothing to scroll".
pub fn modal_last_scroll(
    l: &Layout,
    cfg: &ChromeConfig,
    m: &Measurer,
    title: &str,
    rows: &[crate::modal::ModalRow],
) -> usize {
    let m = &modal_measurer(m, cfg);
    // With a pinned footer the last **scrolling** row is the one before the
    // marker: the footer is always on the page. The **foot** is the same: it
    // stands at the panel's bottom and never scrolls.
    let body_end = pin_index(rows).or(foot_index(rows)).unwrap_or(rows.len());
    let Some(last) = body_end.checked_sub(1) else {
        return 0;
    };
    (0..rows.len())
        .find(|&scroll| {
            let geo = modal_geometry(l, cfg, m, title, rows, scroll, None);
            modal_row_band(&geo, cfg, m, last).is_some()
        })
        .unwrap_or(0)
}

/// The geometry of an input row's **label, field and value**.
///
/// ## Why this is a value and not an argument list
///
/// Because the **painter** and the **window** both need it and must not
/// disagree: the painter draws the value where this says, and the window
/// measures a click against it to find the caret. Two copies of
/// "where does the value start" is a caret that lands one character to the
/// left of where the text is.
///
/// ## Why the **field** is here
///
/// The same [`crate::control_width::field_band`] the painter plates is the band
/// a click is measured against, so the caret and the well cannot drift.
#[derive(Debug, Clone, PartialEq)]
pub struct InputLayout {
    /// The label, cut to the room the row's **text column** has.
    pub label: String,
    /// The width of that label.
    pub label_w: f32,
    /// The field's rectangle — the value's well.
    pub field: Band,
    /// Where the **value** starts, in pixels from the window's left edge.
    pub value_x: f32,
}

/// Where a **tags row**'s text input starts — the value column, after the chips.
///
/// ## Why the chips are asked about and not measured again
///
/// A tags row is a row of **removable chips** and a text input beside them,
/// and the input starts where the chips end. The chips' geometry is
/// [`super::modal_draw::tag_chip_bands`]'s — the same function the painter
/// draws them with — so a click that puts the caret in the input cannot land
/// it on a chip, and the two cannot drift apart.
///
/// `value_x` is where the **value column** starts (the chips' own left edge),
/// and the label column is recovered from it: the painter's own arithmetic
/// puts the first chip at `band.x + label_column + MODAL_VALUE_GAP`, so the
/// column that produces `value_x` is the one the chips are measured against.
pub fn tags_input_origin(m: &Measurer, band: &Band, value_x: f32, tags: &[String]) -> f32 {
    let label_column = value_x - band.x - super::modal_draw::MODAL_VALUE_GAP;
    let chips = super::modal_draw::tag_chip_bands(m, band, tags, label_column);
    chips.last().map_or(value_x, |(_, remove)| {
        remove.x + remove.w + crate::design::fixed::TAG_REMOVE_GAP
    })
}

/// Where an input row's label ends and its field and value begin.
///
/// ## Why the label is no longer cut to **half the row**
///
/// The label is cut to the **text column**.
///
/// The field, and therefore the text column, comes from
/// [`crate::control_width::field_band`]: one call for the kind's width, the
/// shared column and the row's own line.
pub fn input_layout(
    m: &Measurer,
    cfg: &ChromeConfig,
    band: &Band,
    kind: crate::control_width::ControlKind,
    label: &str,
    label_column: f32,
) -> InputLayout {
    let m = &modal_measurer(m, cfg);
    input_layout_in_width(m, cfg, band, kind, label, label_column, None)
}

/// [`input_layout`] with the form's **one** field width.
///
/// `field_w` is the form's own width and **not** the value's kind's width, so
/// every field of the form stands on one straight edge: the *Port* field was
/// a **number's** field — eight characters — beside three text fields of
/// twenty-four.
pub fn input_layout_in_width(
    m: &Measurer,
    cfg: &ChromeConfig,
    band: &Band,
    kind: crate::control_width::ControlKind,
    label: &str,
    label_column: f32,
    field_w: Option<f32>,
) -> InputLayout {
    let m = &modal_measurer(m, cfg);
    // The field follows the form's **label column** (the widest label of its group),
    // or — when the caller has no column — its own label and one gap.
    // A form's label column is shared by every row. Letting one unusually
    // wide label push just its own field right made that field narrower than
    // its neighbours; long labels are clipped to the shared column instead.
    let left = if label_column > 0.0 {
        label_column
    } else {
        m.width(label) + MODAL_VALUE_GAP
    };
    let field = match field_w {
        Some(width) => {
            let x = (band.x + left).min(band.x + band.w);
            let room = (band.x + band.w - x).max(0.0);
            Band::at(x, band.y, width.min(room).max(0.0), band.h)
        }
        None => crate::control_width::field_band_after(m, band, kind, cfg, left),
    };
    let text_column = (field.x - band.x - MODAL_VALUE_GAP).max(0.0);
    let label = m.ellipsize(label, text_column);
    let label_w = m.width(&label);
    InputLayout {
        field,
        value_x: field_text_x(&field, cfg),
        label,
        label_w,
    }
}

pub fn input_layout_in_width_popup(
    m: &Measurer,
    cfg: &ChromeConfig,
    band: &Band,
    kind: crate::control_width::ControlKind,
    label: &str,
    label_column: f32,
    field_w: Option<f32>,
) -> InputLayout {
    let m = &modal_measurer(m, cfg);
    let left = if label_column > 0.0 {
        label_column
    } else {
        m.width(label) + MODAL_VALUE_GAP
    };
    let room = (band.x + band.w - (band.x + left).min(band.x + band.w)).max(0.0);
    // **Every** field of a popup is the panel's **one** field width — the
    // width of the field column — so the controls of a form stand on one
    // straight edge.
    //
    // The *Port* field used to be a **number's** field (96 px, eight
    // characters) beside three text fields of twenty-four, and the select
    // beside them was as wide as its longest option: three controls of three
    // widths in one column. The rule gives every field the whole
    // column, and this is that rule.
    //
    // The one exception is a number field that carries a **unit** (the
    // parallel form's timeout and the step editor's delay): the unit is
    // drawn **beside** the field, so that field keeps
    // the narrow width the unit stands next to — and the **caller** says so
    // by naming the width.
    let width = match field_w {
        Some(width) => width.min(room),
        None => room,
    };
    // Text, path and select controls get the popup's field column.
    // The row's minimum preferred width is not the popup's column width.
    input_layout_in_width(m, cfg, band, kind, label, label_column, Some(width))
}

/// Where an input row's label ends and its field and value begin, in a **form
/// page**.
///
/// ## What is **different** from [`input_layout`]
///
/// * the field's width is the **one** field width of the form —
///   `clamp(available − label column, 280, 520)` — and **not** the value's
///   kind's width, so every field of the form stands on one straight edge; and
/// * a **stacked** page (one too narrow for the label column **and** the
///   field's minimum width) puts the field **under** its label, at the label's
///   own x — because a control that does not fit is a control that is **not
///   drawn**, and a setting whose control is not drawn is a setting a person
///   cannot change.
///
/// ## Why the **height** is the row's own
///
/// Because the row is **two lines** tall when it is stacked, and the field
/// stands on the **second** of them: the label on the first, the field under
/// it. The row's own height is the panel's arithmetic, so a stacked row is as
/// tall as the panel's rows are — and the field is centred in the second
/// line.
pub fn input_layout_in(
    m: &Measurer,
    cfg: &ChromeConfig,
    band: &Band,
    kind: crate::control_width::ControlKind,
    label: &str,
    columns: &crate::form_page::FormColumns,
    stacked: bool,
) -> InputLayout {
    let m = &modal_measurer(m, cfg);
    input_layout_in_kind(
        m,
        cfg,
        band,
        kind,
        label,
        columns,
        InputLayoutOptions {
            stacked,
            popup: false,
        },
    )
}

pub fn input_layout_in_popup(
    m: &Measurer,
    cfg: &ChromeConfig,
    band: &Band,
    kind: crate::control_width::ControlKind,
    label: &str,
    columns: &crate::form_page::FormColumns,
    stacked: bool,
) -> InputLayout {
    let m = &modal_measurer(m, cfg);
    input_layout_in_kind(
        m,
        cfg,
        band,
        kind,
        label,
        columns,
        InputLayoutOptions {
            stacked,
            popup: true,
        },
    )
}

#[derive(Clone, Copy)]
pub(super) struct InputLayoutOptions {
    pub(super) stacked: bool,
    pub(super) popup: bool,
}

/// The layout of a field with **no label**: no label column, the field spans the row
/// from the content's left edge to its right edge (the Edit session's note), and a tall
/// row (a multi-line field) keeps its whole height.
pub(super) fn full_width_input_layout(cfg: &ChromeConfig, band: &Band) -> InputLayout {
    let tokens = crate::look::FormTokens::from(cfg);
    let h = if band.h > tokens.button_h * 1.5 {
        band.h
    } else {
        tokens.button_h.min(band.h)
    };
    let field = Band::at(band.x, band.y + (band.h - h).max(0.0) * 0.5, band.w, h);
    InputLayout {
        label: String::new(),
        label_w: 0.0,
        field,
        value_x: field_text_x(&field, cfg),
    }
}

pub(super) fn input_layout_in_kind(
    m: &Measurer,
    cfg: &ChromeConfig,
    band: &Band,
    kind: crate::control_width::ControlKind,
    label: &str,
    columns: &crate::form_page::FormColumns,
    options: InputLayoutOptions,
) -> InputLayout {
    let m = &modal_measurer(m, cfg);
    let InputLayoutOptions { stacked, popup } = options;
    let tokens = crate::look::FormTokens::from(cfg);
    if label.is_empty() {
        return full_width_input_layout(cfg, band);
    }
    if stacked {
        // The field stands **under** the label: at the label's own x, as wide
        // as the row allows, and on the row's **second** line — the label is
        // on the first one, and a field drawn on the first line would be drawn
        // **over** the label.
        let preferred = if popup && kind == crate::control_width::ControlKind::Number {
            crate::design::tokens(cfg).metrics.short_field_w
        } else if popup {
            columns.content_w
        } else {
            columns.field_w
        };
        let w = preferred.min(columns.content_w).max(0.0);
        let h = tokens.button_h.min(band.h);
        let row_h = modal_line_h(cfg);
        let second = band.y + row_h;
        let field = Band::at(band.x, second + (row_h - h).max(0.0) * 0.5, w, h);
        let label_w = m.width(label);
        return InputLayout {
            label: label.to_string(),
            label_w,
            field,
            value_x: field_text_x(&field, cfg),
        };
    }
    // The **one** field width, at the **one** label column: the label column is
    // the field's left edge and the field's width is the form's.
    let left = columns.label_col;
    let x = (band.x + left).min(band.x + band.w);
    let room = (band.x + band.w - x).max(0.0);
    let preferred = if popup {
        if kind == crate::control_width::ControlKind::Number {
            crate::design::tokens(cfg).metrics.short_field_w
        } else {
            room
        }
    } else {
        columns.field_w
    };
    let w = preferred.min(room).max(0.0);
    let h = tokens.button_h.min(band.h);
    let field = Band::at(x, band.y + (band.h - h).max(0.0) * 0.5, w, h);
    let text_column = (left - MODAL_VALUE_GAP).max(0.0);
    let label = m.ellipsize(label, text_column);
    let label_w = m.width(&label);
    InputLayout {
        field,
        value_x: field_text_x(&field, cfg),
        label,
        label_w,
    }
}

/// The control kind of an input row of a **panel**: a number is as wide as every other
/// value (the panel's one value column), unless it carries a unit the caller draws
/// beside it.
pub fn popup_field_kind(key: &str) -> crate::control_width::ControlKind {
    let kind = crate::control_width::kind_for_key(key);
    if kind == crate::control_width::ControlKind::Number
        && crate::control_width::dialog_unit_label(key).is_none()
    {
        crate::control_width::ControlKind::Text
    } else {
        kind
    }
}

/// The **label column** of every row of a form: for an input or a secret row, the widest
/// label of the rows of its group (a group is the rows between two `Group` markers, or the
/// whole form when it has none) plus one gap, never more than 45% of the row — and `0.0`
/// for every other row.
///
/// One column per group is what makes a group read as two columns: the labels at the
/// left, the fields **right after the widest label**, all starting on one edge.
pub fn input_label_columns(
    rows: &[crate::modal::ModalRow],
    m: &Measurer,
    row_w: f32,
    cfg: &ChromeConfig,
) -> Vec<f32> {
    let m = &modal_measurer(m, cfg);
    use crate::modal::ModalRow;
    let label_of = |row: &ModalRow| match row {
        ModalRow::Input { label, .. }
        | ModalRow::Tags { label, .. }
        | ModalRow::Secret { label, .. }
        | ModalRow::Select { label, .. }
        | ModalRow::Labelled { label, .. } => Some(m.width(label)),
        // The class word of a grid line stands in the label column too.
        ModalRow::ChoiceColumn { lead, .. } if !lead.is_empty() => Some(m.width(lead)),
        _ => None,
    };
    let cap = (row_w * 0.45).max(0.0);
    let mut columns = vec![0.0f32; rows.len()];
    if !rows.iter().any(|row| matches!(row, ModalRow::Group(_))) {
        // A **tabbed** panel's column is the widest label of **every** tab,
        // so the fields stand on one edge whichever tab is shown.
        let pages = rows.iter().flat_map(|row| match row {
            ModalRow::Tabs { pages, .. } => pages.iter().flatten().collect::<Vec<_>>(),
            _ => Vec::new(),
        });
        let widest = rows
            .iter()
            .chain(pages)
            .filter_map(&label_of)
            .fold(0.0f32, f32::max);
        // The label column is the **widest label of the panel** plus the
        // layout's own gap (twelve pixels, `MODAL_VALUE_GAP`), clamped to 220
        // — the shape of a `minmax(96px, 150px)` column: the
        // widest label, capped.
        //
        // It used to be the widest label plus sixteen, and the six pixels
        // that are the difference are the gap and the layout's own.
        let metrics = crate::design::tokens(cfg).metrics;
        let label_col =
            (widest + metrics.label_gap).clamp(metrics.label_col, metrics.label_col_max);
        for (index, row) in rows.iter().enumerate() {
            if label_of(row).is_some() || (widest > 0.0 && is_plain_choice(row)) {
                columns[index] = label_col;
            }
        }
        return columns;
    }
    let mut start = 0usize;
    while start < rows.len() {
        let mut end = start + 1;
        while end < rows.len() && !matches!(rows[end], ModalRow::Group(_)) {
            end += 1;
        }
        let widest = rows[start..end]
            .iter()
            .filter_map(&label_of)
            .fold(0.0f32, f32::max);
        for (i, row) in rows[start..end].iter().enumerate() {
            if label_of(row).is_some() || (widest > 0.0 && is_plain_choice(row)) {
                columns[start + i] = widest.min(cap) + MODAL_VALUE_GAP;
            }
        }
        start = end;
    }
    columns
}

/// The column each row stands in: a choice column with `right`
/// shares the line of the row before it, one column further right.
/// ([`crate::modal::ModalRow::ChoiceColumn`])
pub fn column_slots(rows: &[crate::modal::ModalRow]) -> Vec<usize> {
    let mut slot = 0;
    rows.iter()
        .map(|row| {
            match row {
                crate::modal::ModalRow::ChoiceColumn { right: true, .. } => slot += 1,
                _ => slot = 0,
            }
            slot
        })
        .collect()
}

/// Whether a row is a **plain check box** (one label, no table cells): in a
/// form it starts at the **field column**, not at the label's x.
/// A table row (cells joined with the separator) keeps the row's x.
pub fn is_plain_choice(row: &crate::modal::ModalRow) -> bool {
    matches!(row, crate::modal::ModalRow::Choice { label, .. }
        if !label.contains(crate::modal::CELL_SEPARATOR))
}

/// The x of a field's **value**: the plate's left edge plus its own density padding.
///
/// The plate's border is drawn on the field's edge, and a value drawn on it would
/// touch the line. The padding is [`crate::control_width::field_width`]'s own, so the
/// field is as wide as its characters **and** its padding.
pub(super) fn field_text_x(field: &Band, cfg: &ChromeConfig) -> f32 {
    // The field's **text inset** — the token's own eight pixels
    // and not the density's padding: a field's inner margin is
    // part of how the control is composed, not a distance a person chooses.
    field.x + crate::look::FormTokens::from(cfg).field_inset
}

/// How many **lines** a page of the panel can hold.
///
/// The title and the padding are paid for, and the position line at the
/// bottom takes one of the rest when there is something below it — which is
/// the rule [`modal_geometry`] applies, and this is the **same** number so
/// that the window's scroll and the painter's page cannot disagree.
pub fn modal_page_capacity(l: &Layout, cfg: &ChromeConfig, m: &Measurer) -> usize {
    let m = &modal_measurer(m, cfg);
    let pad = modal_pad(cfg);
    // The same line the geometry counts with — a row height on the type scale, not the
    // bare line box, so the window's scroll and the painter's page cannot disagree.
    let row_h = modal_line_h(cfg);
    let title_h = modal_title_h(m, cfg) + modal_body_gap(cfg);
    // The **outer** room the panel may take in the terminal band is its height
    // less the popup margin, and the panel's padding is **inside** it: the
    // frame's margin is the air between the frame and the content, not the air
    // between the panel and the window. The padding is paid out of the body
    // once — the same arithmetic [`modal_geometry`] does, and the reason the two cannot
    // disagree about how many lines a page holds.
    let max_h = (l.terminal.h - crate::design::tokens(cfg).spacing.sm).max(0.0);
    let body_h = (max_h - title_h - pad * 2.0).max(0.0);
    (body_h / row_h).floor() as usize
}

/// The scroll at which the row `focus` is **drawn**, or `None` when no scroll
/// draws it.
///
/// ## Why this is asked in **lines**
///
/// Because a row is not a line any more: a list row is several lines tall,
/// and a page that starts with one shows fewer **rows** than a page of
/// one-line rows. Counting rows would scroll a focused row into a page it
/// does not fit in, and the row would be **cut** — or not drawn at all.
///
/// ## The rule
///
/// The page holds [`modal_page_capacity`] lines, less one for the position
/// line when the panel does not fit entirely. The focused row is drawn when
/// the rows **above** it, plus the row itself, fit in that many lines — and
/// the answer is the **largest** scroll that fits, which is the smallest
/// movement that shows the row.
///
/// ## Why `None`
///
/// A row taller than a page cannot be shown whole, and a half-drawn row is
/// not a row. The honest answer is that there is no scroll that shows it,
/// and the caller leaves the panel where it is.
pub fn modal_scroll_to_reveal(
    l: &Layout,
    cfg: &ChromeConfig,
    m: &Measurer,
    rows: &[crate::modal::ModalRow],
    scroll: usize,
    focus: usize,
) -> Option<usize> {
    let m = &modal_measurer(m, cfg);
    if rows.is_empty() || focus >= rows.len() {
        return None;
    }
    let mut capacity = modal_page_capacity(l, cfg, m);
    // The same line count the geometry uses: a text row that wraps is taller than
    // one line, and a reveal that counted rows would scroll a wrapped row into a
    // page it does not fit in.
    //
    // The geometry's own line counts, so the reveal and the painter cannot disagree
    // about how tall a row is — and a row of **buttons** that wraps onto a second
    // line is as tall as the two lines and the eight pixels between them.
    let geo = modal_geometry(l, cfg, m, "", rows, scroll, None);
    let row_lines: Vec<usize> = geo.row_lines.clone();
    // The pinned footer is always on the page: a focus in it needs no scroll, and
    // its lines are not the body's.
    let mut total: usize = row_lines.iter().sum();
    if let Some(pin) = pin_index(rows) {
        if focus > pin {
            return None;
        }
        let pinned_lines: usize = row_lines[pin + 1..].iter().sum();
        capacity = capacity.saturating_sub(pinned_lines);
        total -= pinned_lines;
    }
    // The position line is reserved only when the panel does not fit entirely —
    // the same rule `modal_geometry` applies, and it does not depend on where
    // the page starts.
    let avail = if total <= capacity {
        capacity
    } else {
        capacity.saturating_sub(1)
    };
    if avail == 0 {
        return None;
    }
    // The focus is **above** the page: the page starts at it.
    if focus < scroll {
        return Some(focus);
    }
    // Walk up from the focused row until the rows above it fit on the page.
    let mut start = focus;
    let mut used = row_lines[focus];
    while used > avail && start > 0 {
        start -= 1;
        used += row_lines[start];
    }
    if used > avail {
        return None;
    }
    Some(start)
}

/// The band the panel's **foot buttons** are drawn in.
///
/// The foot's band is the **whole** foot — the buttons and, when the note
/// needs a line of its own, the note's line **above** them — and the
/// buttons stand in the **lower** part of it.
///
/// `None` when the panel has no foot.
pub fn modal_foot_buttons_band(geo: &PanelGeometry, cfg: &ChromeConfig) -> Option<Band> {
    geo.foot?;
    let _ = cfg;
    let foot = geo.foot_band?;
    Some(Band::at(
        foot.x,
        foot.y + (foot.h - geo.foot_buttons_h),
        foot.w,
        geo.foot_buttons_h,
    ))
}

/// The band one row of the panel occupies, or `None` when it is off the panel's bottom.
///
/// The painter and the hit map cannot disagree about this rectangle, so it is a function
/// rather than arithmetic written twice — and `visible` rows is the same count
/// [`modal_geometry`] gave, so the last row drawn is the last row that fits.
///
/// ## `row` is the row's **own** index
///
/// Not the index inside the visible page: a row's band depends on the heights of the
/// rows **above** it, and those are the rows of the whole panel — the ones the page
/// skipped included. So the number the caller has is the row's own index, and the
/// geometry knows where the page starts.
/// The **open list** of a select row in a **sheet** — where it is drawn and
/// what it holds.
///
/// The list is the window's **one** list ([`crate::chrome::Dropdown`]): the same one the
/// Settings page's choices open. It is placed **below or above** the control it belongs
/// to and inside the panel's own band, so a list that ran off the panel's edge would be
/// a list whose last option could not be seen.
///
/// `None` when the row is not on the screen, or when it is not a select.
#[allow(
    clippy::too_many_arguments,
    reason = "the list's place is the panel's own geometry — the window, the title, the rows, the scroll and the position are five facts and not one"
)]
pub fn sheet_select_popup(
    m: &Measurer,
    cfg: &ChromeConfig,
    l: &Layout,
    title: &str,
    rows: &[crate::modal::ModalRow],
    scroll: usize,
    origin: Option<(f32, f32)>,
    popup: &crate::modal::SelectPopup,
) -> Option<crate::chrome::DropdownLayout> {
    let m = &modal_measurer(m, cfg);
    let geo = modal_geometry(l, cfg, m, title, rows, scroll, origin);
    let band = modal_row_band(&geo, cfg, m, popup.row);
    let band = band?;
    let Some(crate::modal::ModalRow::Select { options, .. }) = rows.get(popup.row) else {
        return None;
    };
    if options.is_empty() {
        return None;
    }
    let widest_w = options
        .iter()
        .map(|option| m.width(option.display()))
        .fold(0.0f32, f32::max);
    // The **same** layout the painter draws the control with and the hit map presses:
    // a panel with groups is a form and has the form page's columns.
    let label_columns = input_label_columns(rows, m, modal_wrap_width(l, cfg), cfg);
    let label_column = label_columns.get(popup.row).copied().unwrap_or(0.0);
    let layout = match super::hits::form_columns_for(rows, m, cfg, geo.band.w - geo.rail_w) {
        Some(columns) => select_layout_in_panel_form(m, cfg, &band, &columns),
        None => select_layout_in(m, cfg, &band, widest_w, label_column),
    };
    let options: Vec<crate::chrome::DropdownOption> = options
        .iter()
        .map(|option| {
            crate::chrome::DropdownOption::new(option.value.clone(), option.label.clone())
        })
        .collect();
    Some(crate::chrome::dropdown_layout(
        m,
        cfg,
        &layout.field,
        &geo.band,
        &options,
        popup.list.scroll,
        modal_line_h(cfg),
    ))
}

/// Whether a row is a **trailing** button row — one that shares the row above
/// it.
pub fn is_trailing_row(row: &crate::modal::ModalRow) -> bool {
    matches!(
        row,
        crate::modal::ModalRow::Buttons { buttons, .. }
            if !buttons.is_empty() && buttons.iter().all(|button| button.trailing)
    )
}

pub fn modal_row_band(
    geo: &PanelGeometry,
    cfg: &ChromeConfig,
    m: &Measurer,
    row: usize,
) -> Option<Band> {
    let m = &modal_measurer(m, cfg);
    modal_row_band_with(geo, cfg, m, row, geo.rows.as_slice())
}

/// The same band, with the **rows** the geometry measured.
pub fn modal_row_band_with(
    geo: &PanelGeometry,
    cfg: &ChromeConfig,
    m: &Measurer,
    row: usize,
    rows: &[crate::modal::ModalRow],
) -> Option<Band> {
    let m = &modal_measurer(m, cfg);
    let rail_shift = match geo.nav_row {
        Some(nav) if row > nav => geo.rail_w,
        _ => 0.0,
    };
    // The **rail**: the navigation list at the left of the body, from where the
    // rows after it start, and it stays when the body scrolls past it.
    if geo.nav_row == Some(row) {
        let crate::modal::ModalRow::Nav { items, .. } = rows.get(row)? else {
            return None;
        };
        let pad = modal_pad(cfg);
        let top = geo.band.y + pad + geo.title_body_h;
        let y = if geo.scroll < row {
            top + geo.row_heights[geo.scroll..row].iter().sum::<f32>()
                + geo.row_gaps[geo.scroll..row].iter().sum::<f32>()
        } else {
            top
        };
        let tokens = crate::design::tokens(cfg);
        let bottom = geo.footer.map_or(geo.band.y + geo.band.h - pad, |f| f.y);
        let h = (tokens.metrics.nav_item_h * items.len() as f32).min((bottom - y).max(0.0));
        return Some(Band::at(geo.band.x + pad, y, tokens.metrics.nav_w, h));
    }
    // The **pinned footer**: at the panel's bottom, whatever the scroll.
    if let Some((first, _total)) = geo.pinned {
        if row >= first {
            let pad = modal_pad(cfg);
            let remaining: f32 = geo.row_heights[row..].iter().sum();
            let y = geo.band.y + geo.band.h - pad - remaining;
            return Some(Band::at(
                geo.band.x + pad + rail_shift,
                y,
                (geo.band.w - pad * 2.0 - rail_shift).max(0.0),
                geo.row_heights[row],
            ));
        }
    }
    // The **foot** — the panel's last row of buttons — stands at the panel's
    // bottom, under its own rule, whatever the scroll.
    if let Some(foot) = geo.foot {
        if row == foot {
            // The foot's band is the **buttons' own height** — the lines of
            // buttons and the eight pixels between them — and not a whole
            // number of rows: a foot that wraps onto a second line needs
            // the two lines and the gap between them, which no number of
            // rows says exactly.
            return geo.foot_band;
        }
    }
    if row < geo.scroll {
        return None;
    }
    // The **trailing** button row shares the row above it: it stands at the
    // end of that row's field, and the field gives the room.
    if geo.trailing_rows.get(row).copied().unwrap_or(false) {
        if let Some(crate::modal::ModalRow::Buttons { buttons, .. }) = rows.get(row) {
            let above = modal_row_band(geo, cfg, m, row.saturating_sub(1))?;
            let tokens = crate::look::FormTokens::from(cfg);
            let label = buttons
                .first()
                .map(|button| button.label.clone())
                .unwrap_or_default();
            let w = (m.width(&label) + tokens.button_pad * 2.0).max(tokens.button_min_w);
            // `above` is the field's band **already shortened** by this
            // button and its gap, so the button stands **after** it — not on
            // its end, where it covered the path.
            return Some(Band::at(
                above.x + above.w + tokens.button_gap,
                above.y,
                w,
                above.h.min(tokens.button_h),
            ));
        }
    }
    let lines = *geo.row_lines.get(row)?;
    let right_column =
        geo.two_column_choices && geo.right_column_rows.get(row).copied().unwrap_or(false);
    if lines == 0 && !right_column {
        return None;
    }
    // The lines the rows **between** the page's first row and this one take.
    let used: usize = geo.row_lines[geo.scroll..row].iter().sum();
    // A row that does not fit whole is not drawn at all: half a list is a list whose
    // items are cut in half, and the panel is drawn no taller than its content.
    if used + lines > geo.page_lines {
        return None;
    }
    let pad = modal_pad(cfg);
    // The row's band is one **row height** per line it holds: the measured line plus
    // the density's padding, on the grid. The painter draws its text inside that band
    // with the same function, so a row is never counted at one height and drawn at
    // another.
    let h = if right_column {
        // The cells of a grid line are as tall as the line's first cell.
        let base = row.saturating_sub(geo.column_slots.get(row).copied().unwrap_or(0));
        geo.row_heights
            .get(base)
            .copied()
            .unwrap_or_else(|| modal_line_h(cfg))
    } else {
        geo.row_heights[row]
    };
    let mut y = geo.band.y
        + pad
        + geo.title_body_h
        + geo.row_heights[geo.scroll..row].iter().sum::<f32>()
        + geo.row_gaps[geo.scroll..row].iter().sum::<f32>();
    let slot = geo.column_slots.get(row).copied().unwrap_or(0);
    if right_column && row > geo.scroll {
        // The line's own row is `slot` rows up; the rows between take no height.
        let base = row.saturating_sub(slot).max(geo.scroll);
        y -= geo.row_heights[base..row].iter().sum::<f32>()
            + geo.row_gaps[base..row].iter().sum::<f32>();
    }
    let mut x = geo.band.x + pad + rail_shift;
    let mut w = (geo.band.w - pad * 2.0 - rail_shift).max(0.0);
    if geo.two_column_choices && geo.choice_columns > 2 && geo.choice_column_rows[row] {
        // A line of three or more choices (the permission grid): equal columns.
        let gap = crate::design::tokens(cfg).spacing.lg;
        let n = geo.choice_columns as f32;
        // A line with a **lead** (the class of a permission) keeps the label
        // column free for it, and its boxes start after the column.
        let first = row.saturating_sub(slot);
        let lead = if matches!(
            rows.get(first),
            Some(crate::modal::ModalRow::ChoiceColumn { lead, .. }) if !lead.is_empty()
        ) {
            // The label column of the form: the boxes start where the field
            // under them (Mode) starts.
            input_label_columns(rows, m, w, cfg)
                .get(first)
                .copied()
                .unwrap_or(0.0)
        } else {
            0.0
        };
        x += lead;
        w = ((w - lead - gap * (n - 1.0)) / n).max(0.0);
        x += slot as f32 * (w + gap);
    } else if geo.two_column_choices && geo.right_column_rows[row] {
        let gap = crate::design::tokens(cfg).spacing.lg;
        w = ((geo.band.w - pad * 2.0 - gap) * 0.5).max(0.0);
        x = geo.band.x + geo.band.w - pad - w;
    } else if geo.two_column_choices && geo.choice_column_rows[row] {
        w = ((geo.band.w - pad * 2.0 - crate::design::tokens(cfg).spacing.lg) * 0.5).max(0.0);
    }
    if y + h > geo.band.y + geo.band.h {
        return None;
    }
    // The row **above** a trailing button gives the button its room: the
    // field ends where the button begins.
    let trailing_w = rows
        .get(row + 1)
        .filter(|next| is_trailing_row(next))
        .and_then(|next| match next {
            crate::modal::ModalRow::Buttons { buttons, .. } => {
                let tokens = crate::look::FormTokens::from(cfg);
                let label = buttons
                    .first()
                    .map(|button| button.label.clone())
                    .unwrap_or_default();
                Some(
                    (m.width(&label) + tokens.button_pad * 2.0).max(tokens.button_min_w)
                        + tokens.button_gap,
                )
            }
            _ => None,
        })
        .unwrap_or(0.0);
    if trailing_w > 0.0 {
        w = (w - trailing_w).max(0.0);
    }
    Some(Band::at(x, y, w, h))
}

/// The session property sheet's geometry — the **one** answer for its strip,
/// its group box and its foot.
///
/// ## One layout, three readers
///
/// The painter, the hit map and the layout tests all read this one function:
/// the strip comes from [`category_strip`] — the Settings page's own strip rule — the group box is [`crate::widgets::group_box`]'s etched
/// idiom, and the foot's bands are
/// [`crate::settings_page::foot_button_bands`]'s right-aligned **OK · Cancel ·
/// Apply**.
///
/// ## What the strip is drawn from
///
/// The rows carry the strip's own facts — [`crate::modal::ModalRow::Tabs`]'s
/// `labels`, `selected`, `legend` and `counts` — because the chrome borrows the
/// panel as rows and never sees the model. The strip scrolls from `0`: the
/// four tabs fit an ordinary panel, and a strip whose window had moved under
/// the person would be a position this sheet does not own (the window's
/// session strip keeps its own; this one is the page's picture, reused in
/// purpose and not in ledger).
#[derive(Debug, Clone, PartialEq)]
pub struct SheetLayout {
    /// The panel's whole band — [`modal_geometry`]'s answer.
    pub band: Band,
    /// The strip's band — [`category_strip`]'s input, also the place its
    /// `surface_0` fill and its scroll arrows are drawn.
    pub strip: Band,
    /// The strip, measured by the **page's own** strip rule.
    pub tabs: CategoryStrip,
    /// Which row is the strip's, so the painter and the hit map can answer the
    /// tabs without re-asking where the row is.
    pub tabs_row: Option<usize>,
    /// The one etched group box around the shown tab's fields, its `legend`
    /// standing on the frame's top edge.
    pub group: widgets::GroupBox,
    /// One band per modal row — [`modal_row_band`]'s answer, an empty band
    /// where the row is off the page, because the painter draws nothing there
    /// and neither may a target live.
    pub rows: Vec<Band>,
    /// The foot's band — the **last** row's, the row that carries the page's
    /// three buttons.
    pub foot: Band,
    /// The foot's buttons, [`crate::settings_page::foot_button_bands`]'s
    /// answer in the page's own order **OK · Cancel · Apply**.
    pub foot_buttons: [Option<Band>; 3],
    /// The sheet's **one field width**.
    ///
    /// Every field of the sheet is as wide as the **widest** of them, so the
    /// values stand on one straight edge. The *Port* field was a **number's**
    /// field — eight characters — beside three text fields of twenty-four, and
    /// a form whose fields are four widths is not one column of fields.
    pub field_w: f32,
}

/// The strip's facts, read **from the rows** — the painter's and the hit map's
/// one route to them.
///
/// The returns are `(titles, legends, counts, selected)`, the four words
/// [`sheet_layout`] is asked with: titles are every tab's, the legends are the
/// shown tab's at `selected` and empty elsewhere (only `tab_legends[selected]`
/// is ever read — the box is around one tab), and the counts are the badges'
/// numbers in the rows' own order. `None` when the rows are not a sheet's.
pub fn sheet_facts(rows: &[crate::modal::ModalRow]) -> Option<SheetFacts> {
    let tabs_row = rows
        .iter()
        .position(|row| matches!(row, crate::modal::ModalRow::Tabs { .. }))?;
    let crate::modal::ModalRow::Tabs {
        labels,
        selected,
        legend,
        counts,
        ..
    } = &rows[tabs_row]
    else {
        return None;
    };
    let mut legends = vec![String::new(); labels.len().max(1)];
    let at = (*selected).min(legends.len() - 1);
    legends[at] = legend.clone();
    Some(SheetFacts {
        titles: labels.clone(),
        legends,
        counts: counts.clone(),
        selected: *selected,
        tabs_row,
    })
}

/// The facts [`sheet_facts`] reads back, and [`sheet_layout`]'s four words.
#[derive(Clone, Debug, PartialEq)]
pub struct SheetFacts {
    /// Every tab's name, in [`crate::session_sheet::Tab::ALL`]'s order.
    pub titles: Vec<String>,
    /// The legends — one of these is the shown tab's, at `selected`.
    pub legends: Vec<String>,
    /// The strip's badges, in the tabs' order.
    pub counts: Vec<usize>,
    /// Which tab the sheet shows.
    pub selected: usize,
    /// Which row the strip's is.
    pub tabs_row: usize,
}

/// Measures a session property sheet over its rows.
///
/// One function for the painter, the hit map and the tests, so the three can
/// not disagree about where the tabs, the box and the foot are. The rows are
/// the sheet's own shape — a [`crate::modal::ModalRow::Tabs`] row among them —
/// and the strip's facts (`titles`, `legends` for the shown tab, `counts`,
/// `selected`) arrive beside them, read from the row by the caller that has
/// the facts and not re-derived here.
#[allow(
    clippy::too_many_arguments,
    reason = "the sheet's geometry is one call with the page's own facts — a request struct would only rename the four strip words the row already carries"
)]
pub fn sheet_layout(
    l: &Layout,
    cfg: &ChromeConfig,
    m: &Measurer,
    title: &str,
    rows: &[crate::modal::ModalRow],
    scroll: usize,
    origin: Option<(f32, f32)>,
    tab_titles: &[String],
    tab_legends: &[String],
    tab_counts: &[usize],
) -> SheetLayout {
    let m = &modal_measurer(m, cfg);
    let geo = modal_geometry(l, cfg, m, title, rows, scroll, origin);
    let row_h = modal_line_h(cfg);
    // One band per row, in the rows' numbering: the painter and the hit map
    // walk the sheet by this list, and a row off the page is an empty band —
    // the painter draws nothing there and neither may a target live.
    let row_bands: Vec<Band> = (0..rows.len())
        .map(|i| {
            let mut band = modal_row_band(&geo, cfg, m, i)
                .unwrap_or_else(|| Band::at(geo.band.x, geo.band.y, 0.0, 0.0));
            if !band.is_empty() {
                let right = band.x + band.w;
                band.x = on_grid(band.x, cfg);
                let unit = cfg.spacing_unit.max(1.0);
                band.w = ((right - band.x).max(0.0) / unit).floor() * unit;
            }
            band
        })
        .collect();

    // --- the strip ----------------------------------------------------------
    // The strip rides the **top** of its row's band, with the page's crown
    // above it: the band is a whole number of rows tall (`modal_row_lines`
    // rounds the strip's **and the legend's** height up into rows), and the
    // slack the rounding left is the legend's line **below** the strip — the
    // legend stands on the group's frame, and the frame is below the strip.
    let tabs_row = rows
        .iter()
        .position(|row| matches!(row, crate::modal::ModalRow::Tabs { .. }));
    let strip_h = crate::type_scale::on_grid(cfg.tab_bar_height, cfg);
    let crown = crate::type_scale::on_grid(cfg.corner_radius, cfg);
    let strip = match tabs_row.map(|i| row_bands[i]) {
        Some(band) if !band.is_empty() => {
            Band::at(on_grid(band.x, cfg), band.y + crown, band.w, strip_h)
        }
        _ => Band::at(geo.band.x, geo.band.y, 0.0, 0.0),
    };
    let titles: Vec<&str> = tab_titles.iter().map(String::as_str).collect();
    let strip_scroll = 0usize;
    let selected = tabs_row
        .and_then(|i| match &rows[i] {
            crate::modal::ModalRow::Tabs { selected, .. } => Some(*selected),
            _ => None,
        })
        .unwrap_or(0);
    let tabs = category_strip(
        strip,
        m,
        cfg,
        &titles,
        tab_counts,
        selected,
        strip_scroll,
        crown,
    );

    // --- the group box ------------------------------------------------------
    // The body is the **fields' own span** — the rows between the strip's row
    // and the sheet's first buttons row — with the density's gap above and
    // below, so the etched frame sits in the air the rows already have and no
    // row is moved for the box's sake. The legend rides the frame's top edge
    // (`widgets::group_box` cuts its line around it), the page idiom.
    let gap = cfg.density.gap_px(cfg.spacing_unit);
    let field_len = tabs_row
        .and_then(|tabs_i| {
            rows[tabs_i + 1..]
                .iter()
                .position(|row| matches!(row, crate::modal::ModalRow::Buttons { .. }))
                .map(|offset| tabs_i + 1 + offset)
        })
        .unwrap_or(rows.len());
    let field_bands: Vec<Band> = match tabs_row {
        Some(tabs_i) => {
            let (_, rest) = row_bands.split_at(tabs_i + 1);
            rest[..field_len - tabs_i - 1]
                .iter()
                .copied()
                .filter(|band| !band.is_empty())
                .collect()
        }
        None => Vec::new(),
    };
    let body = match field_bands.split_first() {
        Some((first, _)) if !field_bands.is_empty() => {
            let last = field_bands.last().expect("split_first said there is one");
            // The frame's **top edge** is below the strip — under the crown the
            // tab shapes hang down by — so the legend, which stands on that
            // edge, is clear of the strip and of the shapes. The row's own
            // band keeps the legend's line of air above the first field, the
            // page's own arrangement.
            let top = if strip.is_empty() {
                first.y - gap
            } else {
                strip.y + strip.h + crown
            };
            let bottom = last.y + last.h + gap;
            let body_x = on_grid(first.x, cfg);
            let body_right = first.x + first.w;
            let unit = cfg.spacing_unit.max(1.0);
            let body_w = ((body_right - body_x).max(0.0) / unit).floor() * unit;
            Band::at(body_x, top, body_w, (bottom - top).max(0.0))
        }
        _ => Band::at(geo.band.x, geo.band.y, 0.0, 0.0),
    };
    let legend = tab_legends
        .get(selected)
        .map(String::as_str)
        .unwrap_or_default();
    let group = widgets::group_box(m, cfg, legend, &body);

    // --- the foot -----------------------------------------------------------
    // The **last** row is the foot, and it is placed by the row's own band —
    // the same `modal_row_band` the painter draws the rows from — so the foot
    // cannot sit lower than the panel's last row or higher than its rows end.
    let foot = if rows.is_empty() {
        Band::at(geo.band.x, geo.band.y, 0.0, 0.0)
    } else {
        row_bands[rows.len() - 1]
    };
    // The foot's **buttons** stand in the **lower** part of the foot's band —
    // the same band the generic panel's buttons stand in
    // ([`modal_foot_buttons_band`]), and for the same reason: the foot's
    // **note** (the `rows 1–6 of 61` line) takes a line of its own **above**
    // them when it does not fit beside them, and a button drawn on the foot's
    // **first** line would stand where the note stands.
    //
    // That is what the Serbian **Keys** sheet at 800×600 showed: *redova 1–6
    // od 61* and the *Cancel* button, drawn over each other.
    let foot_buttons_band = Band::at(
        foot.x,
        foot.y + (foot.h - geo.foot_buttons_h).max(0.0),
        foot.w,
        geo.foot_buttons_h,
    );
    let foot_buttons = crate::settings_page::foot_button_bands(
        &foot_buttons_band,
        row_h,
        m,
        cfg,
        &crate::settings_page::PAGE_BUTTONS.map(|button| button.label()),
    );

    // The sheet's **one field width**: every field of the sheet is as wide as
    // the **widest** of them.
    //
    // The *Port* field was a **number's** field — eight characters — beside
    // three text fields of twenty-four, and the values did not stand on one
    // edge: a form whose fields are four widths is not one column of fields.
    let field_w = sheet_field_width(m, cfg, rows);

    SheetLayout {
        band: geo.band,
        strip,
        tabs,
        tabs_row,
        group,
        rows: row_bands,
        foot,
        foot_buttons,
        field_w,
    }
}

/// The **one field width** of a sheet: the whole value column.
///
/// Every value control of a sheet — the text fields, the secret, the path and
/// the selects — is as wide as the column the label column leaves, so the
/// values stand on one straight edge at both ends. The selects always took the
/// column (`select_layout_in`), while the fields took the width of 24 digits,
/// so the *Jump host* field was narrower than the *Host key checking* select
/// beside it, and the caret measured against the column, not the narrower plate.
/// The answer is [`f32::INFINITY`]: "the column", which the row clamps to its room.
pub(super) fn sheet_field_width(
    _m: &Measurer,
    _cfg: &ChromeConfig,
    _rows: &[crate::modal::ModalRow],
) -> f32 {
    f32::INFINITY
}

/// The `rows 12–27 of 34` line, or `None` when everything fits.
pub fn modal_scroll_note(scroll: usize, visible: usize, rows: usize) -> Option<String> {
    if scroll + visible >= rows {
        return None;
    }
    let first = (scroll + 1).to_string();
    let last = (scroll + visible).to_string();
    let total = rows.to_string();
    Some(emuterra_session::tr!(
        "status.rows-of",
        "first" => &first,
        "last" => &last,
        "total" => &total
    ))
}
