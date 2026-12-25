//! ## What this is
//!
//! A selection rendered as a `<pre>` of `<span style>` runs, so that a mail
//! client or a browser pastes it **with its colours**. The plain text of the
//! same selection is [`Selection::text`]'s job and is not this module's —
//! this one answers "what does the selection look like".
//!
//! ## The rules
//!
//! 1. **One `<span>` per run of equal colour and attributes.** A selection
//!    of one colour is **one** span, not one span per cell: a mail client
//!    that receives two hundred spans for one yellow line is a mail client
//!    that has to work hard for a colour that is the same throughout.
//! 2. **The colours come from the pane's palette.** A colour is resolved
//!    through [`Palette`] and never through a table written out here, so an
//!    `OSC 4` change is honoured: the copy carries the colour the program
//!    asked for.
//! 3. **The text is escaped.** `&`, `<`, `>` and `"` become entities, so the
//!    text of a terminal cannot become markup of the page that receives it.
//! 4. **The text rules are the selection's own.** A wrapped row and the row
//!    it continues into are **one** line of text (no newline between them),
//!    every other row ends in a newline, the trailing blanks of a row are
//!    dropped and a wide character is copied **once** — the same rules
//!    [`Selection::text`] follows, because the HTML and the plain text must
//!    say the same thing.
//!
//! ## What this module does **not** do
//!
//! This module is the **text** of the HTML, so that the window, the command
//! line and any other front end answer the same question in the same way.

use crate::attrs::Underline;
use crate::cell::Cell;
use crate::color::Rgb;
use crate::grid::{Grid, LineId};
use crate::palette::Palette;
use crate::selection::{Selection, SelectionMode};

/// The style of a run of cells: the two colours and the three attributes
/// that a reader can see.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Style {
    /// The text colour, already resolved through the palette.
    fg: Rgb,
    /// The background colour, already resolved through the palette.
    bg: Rgb,
    /// Bold (SGR 1).
    bold: bool,
    /// Italic (SGR 3).
    italic: bool,
    /// Underlining (SGR 4).
    underline: Underline,
}

impl Style {
    /// The style of one cell, resolved through the palette.
    ///
    /// The **inverse** attribute (SGR 7) is resolved here and not carried
    /// as an attribute: the colours it swaps are already swapped, so two
    /// cells that look the same are one run even when one of them says
    /// `SGR 7` and the other does not.
    fn of(cell: &Cell, palette: &Palette) -> Style {
        let mut fg = cell.fg().resolve(palette);
        // The **default** background is the palette's background and not its
        // foreground: `Color::resolve` answers the default with the
        // foreground, because that is right for a *text* colour and wrong for
        // the surface behind it.
        let mut bg = if cell.bg().is_default() {
            palette.bg()
        } else {
            cell.bg().resolve(palette)
        };
        if cell.attrs().inverse() {
            std::mem::swap(&mut fg, &mut bg);
        }
        Style {
            fg,
            bg,
            bold: cell.attrs().bold(),
            italic: cell.attrs().italic(),
            underline: cell.attrs().underline(),
        }
    }

    /// The `style` attribute of a run.
    ///
    /// The colours are always there; the three attributes are added only
    /// when they are on, so a span is the smallest description of its run
    /// that is still complete.
    fn css(self) -> String {
        let mut css = format!("color:#{};background-color:#{}", hex(self.fg), hex(self.bg));
        if self.bold {
            css.push_str(";font-weight:bold");
        }
        if self.italic {
            css.push_str(";font-style:italic");
        }
        match self.underline {
            Underline::None => {}
            Underline::Single => css.push_str(";text-decoration:underline"),
            Underline::Double => css.push_str(";text-decoration:underline double"),
            Underline::Curly => css.push_str(";text-decoration:underline wavy"),
        }
        css
    }
}

/// The colour as the six hex digits a stylesheet wants.
fn hex(colour: Rgb) -> String {
    format!("{:02x}{:02x}{:02x}", colour.0, colour.1, colour.2)
}

/// Escapes the four characters that would otherwise become markup.
///
/// `&` first — the other three replacements introduce `&` themselves, and a
/// `&` escaped after them would be escaped twice.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

/// The selection as HTML: a `<pre>` of `<span style>` runs.
///
/// The colours are resolved through `palette`, so the HTML carries the
/// colours **in force** — a program that changed the palette with `OSC 4`
/// gets its own colours in the copy.
///
/// A selection that is **not valid** for this grid — its lines are gone, or
/// the rows were re-laid under another epoch — produces an **empty
/// string**: a selection whose text is gone must not answer with other
/// text, and the HTML of nothing is nothing.
pub fn selection_html(grid: &Grid, selection: &Selection, palette: &Palette) -> String {
    selection_html_bounded(grid, selection, palette, 0).html
}

/// The HTML of a selection, **bounded** by a limit in bytes.
///
/// The HTML is up to **60.26×** the text, so a limit that counted only the
/// text let a 10 MB selection put **602 MB** on the clipboard.
///
/// The rows are written **one at a time** and the walk **stops** as soon as
/// the size passes the limit, so the cost of a copy that is going to be
/// refused is the limit and not the size of the selection.
///
/// A limit of `0` means **no limit**, the schema's own wording.
pub fn selection_html_bounded(
    grid: &Grid,
    selection: &Selection,
    palette: &Palette,
    limit: usize,
) -> BoundedHtml {
    let mut answer = BoundedHtml::default();
    if !selection.is_valid_for(grid) {
        return answer;
    }
    answer.valid = true;
    let first = selection.anchor.line.0.min(selection.head.line.0);
    let last = selection.anchor.line.0.max(selection.head.line.0);
    let mut body = String::new();
    // Whether the row before this one **continues into** it: a row that
    // continues is **one** line of text, so no newline separates the two.
    let mut previous_joins_next = true;
    let mut wrote = 0usize;
    for id in first..=last {
        let line_id = LineId(id);
        let Some(line) = grid.line(line_id) else {
            continue;
        };
        let len = line.cells().len() as u16;
        let Some((lo, hi)) = selection.spans_for_row(line_id, len) else {
            continue;
        };
        let Some(row) = row_of(&line, selection, palette, lo, hi, id, last) else {
            continue;
        };
        if wrote > 0 && !previous_joins_next {
            // A row that continues into the next one is **one** line of text:
            // the wrap is not a line break. The plain text follows the same
            // rule, and the two must not disagree.
            body.push('\n');
        }
        body.push_str(&row.html());
        previous_joins_next = row.joins_next;
        wrote += 1;
        answer.rows_read += 1;
        if limit > 0 && body.len() + PRE.len() > limit {
            answer.over_limit = true;
            break;
        }
    }
    if wrote == 0 {
        // A selection with no rows in it has no HTML: the HTML of nothing is
        // nothing.
        return answer;
    }
    answer.html = format!("<pre>{body}</pre>");
    answer.bytes = answer.html.len();
    answer
}

/// The wrapper of every HTML copy, and its length.
///
/// The limit is compared with the **whole** HTML, so the wrapper is counted.
const PRE: &str = "<pre></pre>";

/// The HTML of a selection, and what it cost to build it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BoundedHtml {
    /// The HTML that was written.
    ///
    /// When the limit was passed, this is the **head** of the selection and
    /// it is **not** the HTML of the copy: the copy was refused and nothing
    /// is written.
    pub html: String,
    /// How many bytes the HTML has.
    pub bytes: usize,
    /// How many rows the walk read.
    pub rows_read: usize,
    /// Whether the size passed the limit.
    pub over_limit: bool,
    /// Whether the selection was valid for the grid it was read from.
    pub valid: bool,
}

/// One row of the selection, ready to be written out.
struct Row {
    /// The cells of the row, with the style of each.
    cells: Vec<(char, Style)>,
    /// Whether this row **continues into the next one** — a wrapped row.
    ///
    /// A wrapped row joins the next one without a newline, so the pair is
    /// one line of text. A rectangle does not join them: a rectangle is
    /// rows.
    joins_next: bool,
}

impl Row {
    /// The row's HTML: one `<span>` per run of equal style.
    fn html(&self) -> String {
        let mut out = String::new();
        let mut run: Vec<char> = Vec::new();
        let mut style: Option<Style> = None;
        for (ch, cell_style) in &self.cells {
            match style {
                Some(s) if s == *cell_style => run.push(*ch),
                Some(s) => {
                    out.push_str(&span(&s, &run));
                    run.clear();
                    run.push(*ch);
                    style = Some(*cell_style);
                }
                None => {
                    run.push(*ch);
                    style = Some(*cell_style);
                }
            }
        }
        if let Some(s) = style {
            out.push_str(&span(&s, &run));
        }
        out
    }
}

/// One run of cells, as a `<span>`.
fn span(style: &Style, text: &[char]) -> String {
    let body: String = text.iter().collect();
    format!("<span style=\"{}\">{}</span>", style.css(), escape(&body))
}

/// One row of the selection, ready to be written out.
///
/// `None` when the row carries nothing at all.
fn row_of(
    line: &crate::grid::Line,
    selection: &Selection,
    palette: &Palette,
    lo: u16,
    hi: u16,
    id: u64,
    last: u64,
) -> Option<Row> {
    let mut cells: Vec<(char, Style)> = Vec::new();
    for cell in line
        .cells()
        .iter()
        .skip(lo as usize)
        .take((hi - lo) as usize)
    {
        // The second cell of a wide character is a **continuation** and
        // not a character: copying it would copy the wide character
        // twice (the selection's rule 4).
        if cell.width().is_continuation() {
            continue;
        }
        cells.push((cell.ch(), Style::of(cell, palette)));
    }
    // The trailing blanks of a row are the padding of the row and not
    // text — but a row that **continues** is full of the program's own
    // content, and its blanks are the program's too.
    let continues = line.is_wrapped();
    if !continues {
        while cells.last().is_some_and(|(ch, _)| *ch == ' ') {
            cells.pop();
        }
    }
    let joins_next = continues && id < last && !matches!(selection.mode, SelectionMode::Block);
    Some(Row { cells, joins_next })
}
