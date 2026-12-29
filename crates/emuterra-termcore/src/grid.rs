//! The cell grid: rows, cursor, scrolling, blank cells and reflow.
//!
//! ## Why the grid exists separately from the parser
//!
//! `vte` knows what `CSI 2 J` means; it knows nothing about what a "row" is, how
//! many columns the window has, or where the cursor is. That division is the
//! reason this crate exists as a separate one: the parser is generic and can be
//! replaced, the grid carries the window.
//!
//! ## A row holds more cells than the window is wide
//!
//! `Line::cells` is **not** always of length `Grid::cols`. A row can hold more
//! cells than the window is currently wide, and that is deliberate: when
//! narrowing, the content is **not erased**. Going 200 → 80 → 200 is everyday,
//! and with a destructive shortening every return would permanently lose 120
//! columns of every line.
//!
//! The cost: a row that once had 200 cells keeps them until the window grows back
//! past 200.

use std::borrow::Cow;

use unicode_width::UnicodeWidthChar;

use crate::attrs::CellAttrs;
use crate::cell::{Cell, CellWidth};
use crate::color::Color;
use crate::damage::{DamageRegion, Rect};
use crate::modes::Modes;
use crate::palette::Palette;

/// The maximum combining marks per cell.
///
/// It is not a setting: 15 is the limit at which a tail is recognised as abuse
/// rather than taste. It is exposed as `pub` so that the golden table and the
/// fuzz test can use it as a fixed value.
pub const MAX_COMBINING_PER_CELL: usize = 15;

/// What new output does to a viewport that is scrolled back.
///
/// ## Why there are two modes and not a boolean in the grid
///
/// Because the two behaviours are different **rules**, not different strengths of
/// one rule, and they are read at a different moment: `Hold` is a decision about
/// *pushing a line into the history*, `Follow` is a decision about *where the
/// view is*. A grid that took a bool would have to answer "which one" at two
/// places and could give two different answers.
///
/// ## `Hold` is the default, and `terminal.scroll_on_output = false` is it
///
/// That is right when the person is at the bottom — the prompt has to be visible
/// or the terminal looks frozen — and wrong everywhere else, which is what `tail
/// -f` over a build log makes unbearable. `Follow` is still one setting away, for
/// anyone who wants it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputScroll {
    /// Output takes the view to the bottom.
    Follow,
    /// Output leaves the view where it is and moves it with the content, so the
    /// text under the reader stays under the reader.
    Hold,
}

impl Default for OutputScroll {
    /// [`OutputScroll::Hold`], which is what `terminal.scroll_on_output = false`
    /// says and therefore what this project ships.
    fn default() -> Self {
        OutputScroll::Hold
    }
}

/// The width of the default tab stops.
pub const TAB_WIDTH: usize = 8;

/// The **default** tab stops: one every [`TAB_WIDTH`] columns.
///
/// ## Why this is a function and not a line in the constructor
///
/// Because the constructor **forgot** it. The table was filled with `false`
/// — "no tab stops at all" — and only [`Grid::reset`] ever filled it in, so
/// a **fresh** terminal had none: a `TAB` walked to the **last column** of
/// the screen instead of the next multiple of eight, and a program that
/// prints a tab (`ps`, `printf`, a shell's prompt) drew its text in the
/// wrong place.
///
/// The symptom is invisible in a test that never prints a tab, and none of
/// them did — the golden VT fixtures carry no tab either, because the
/// programs that were captured (htop, top, vim, less, tmux) all position
/// their text with cursor addressing rather than with tabs.
fn default_tab_stops(cols: usize) -> Vec<bool> {
    let mut stops = vec![false; cols];
    for i in (0..cols).step_by(TAB_WIDTH) {
        stops[i] = true;
    }
    stops
}

/// The window dimensions in cells.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
}

/// The data that does not fit into a `Cell` and is not common.
///
/// It is held **per row**, not per cell: a line without combining characters —
/// which is almost every line — pays for an empty `Vec` and nothing more. With
/// the opposite layout every cell carries a pointer, i.e. 16 B more per cell
/// exactly where a space and one `u8` would do.
///
/// ## What is in here, and why
///
/// * the **grapheme cluster** — the character with its combining marks;
/// * the **hyperlink id** (`OSC 8`) — the number the grid's table knows the
///   link under.
///
/// The hyperlink id is here and not in [`Cell`] for the reason `cell.rs`'s own
/// header gives: the cell budget is **24 bytes** and the cell already uses 20
/// of them, so a link id in the cell would make **every** cell of **every** row
/// four bytes bigger — for the rows that have no link at all, which is nearly
/// all of them. Here, a row without a link pays **nothing**: the `Vec` is empty
/// and stays empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct LineExtra {
    /// The whole grapheme cluster (`e` + combining marks, or an emoji with ZWJ).
    pub(crate) cluster: Option<Box<str>>,
    /// The hyperlink this cell is part of — the id in the grid's table.
    pub(crate) link: Option<u32>,
}

/// The `OSC 133` marks a row carries.
///
/// ## What the four letters are
///
/// | Letter | Name | What iTerm2's page says |
/// |--------|------|------------------------|
/// | `A` | `FTCS_PROMPT` | *"Sent just before start of shell prompt."* |
/// | `B` | `FTCS_COMMAND_START` | *"Sent just after end of shell prompt, before the user-entered command."* |
/// | `C` | `FTCS_COMMAND_EXECUTED` | *"Sent just before start of command output."* |
/// | `D` | `FTCS_COMMAND_FINISHED` | *"If this command is sent after FTCS_COMMAND_EXECUTED, then it indicates the end of command prompt… `[Ps]` is the command's exit status, a number in the range 0-255."* |
///
/// ## Why the marks are on the row
///
/// Because the mark says something about **this text**: the prompt starts
/// here, the command's text starts at this column, the output starts here,
/// the command that was running here finished with this status. A side table
/// of `(row index, mark)` would hold indices, and an index slides: the
/// history is trimmed, the rows are re-laid, and the mark would end up on
/// other text. The row carries its marks the way it carries "continues".
///
/// ## What a mark does **not** say
///
/// The marks are **not** the command's text. The text is read off the screen
/// between the `B` and the `C` — iTerm2's page says so: *"All text between
/// FTCS_COMMAND_START and FTCS_COMMAND_EXECUTED at the time
/// FTCS_COMMAND_EXECUTED is received excluding terminal whitespace is
/// considered the command the user entered"*, and *"the screen contents are
/// captured without regard to how they came to contain their state"*, because
/// the user edits the command while typing it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LineMarks {
    /// `OSC 133 ; A` — the row starts a shell prompt.
    pub prompt: bool,
    /// `OSC 133 ; B` — where the command's text begins.
    ///
    /// The **offset into the row's logical line**, in cells: the row the mark
    /// is on is the **first** row of that logical line, so a prompt that
    /// wrapped over three rows has its command's start measured from the
    /// first of them. A width change re-lays the rows and the offset does not
    /// move, because the offset counts **cells of content** and the content
    /// is the same before and after the re-lay.
    pub command_col: Option<u16>,
    /// `OSC 133 ; C` — the row is where the command's output begins.
    pub output: bool,
    /// `OSC 133 ; D ; <status>` — the command finished here, with this status.
    ///
    /// `None` on a row that carries **no** `D`. A `D` **without** a status is
    /// [`EXIT_NO_STATUS`], because the protocol allows `OSC 133 ; D` on its
    /// own and a row that carries it must be distinguishable from a row that
    /// carries no `D` at all.
    pub exit: Option<i32>,
}

impl LineMarks {
    /// Whether the row carries no mark at all.
    pub fn is_empty(&self) -> bool {
        !self.prompt && self.command_col.is_none() && !self.output && self.exit.is_none()
    }
}

/// The exit status of a command that finished **without** one.
///
/// The protocol's statuses are `0..=255` (iTerm2's page: *"[Ps] is the
/// command's exit status, a number in the range 0-255"*), so `-1` is free —
/// and it is needed, because `OSC 133 ; D` **without** a status is a
/// sequence of its own and a row that carries it must be distinguishable
/// from a row that carries no `D` at all.
pub const EXIT_NO_STATUS: i32 = -1;

/// The `OSC 133` marks a program can put on a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellMark {
    /// `A` — the prompt starts here.
    Prompt,
    /// `B` — the command's text starts at the cursor.
    CommandStart,
    /// `C` — the command's output starts here.
    CommandOutput,
    /// `D` — the command finished here. `None` is a `D` without a status.
    CommandFinished(Option<i32>),
}

/// The command the marks are describing, while they are being read.
struct PendingCommand {
    /// The row the prompt started on.
    prompt: LineId,
    /// The row the command's text starts on — the **first** row of that
    /// row's logical line.
    base: usize,
    /// Where in that row the command's text starts, in cells.
    offset: u16,
    /// The row the output started on.
    output: Option<LineId>,
    /// The status the command finished with.
    exit: Option<i32>,
    /// The last of the `B` and the `C` that was seen.
    last: LastMark,
}

/// Which of the `B` and the `C` was the last one seen.
///
/// It is what tells a **finished** command from an **aborted** one: the
/// protocol says that a `D` after a `C` finishes the command and that a `D`
/// after a `B` aborts it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LastMark {
    None,
    CommandStart,
    CommandExecuted,
}

impl PendingCommand {
    /// The command, as it is handed out.
    ///
    /// The **text** is not here: it is read off the screen, and the screen is
    /// the grid's — so the caller reads it and hands it over.
    fn into_command(self, text: String) -> Command {
        Command {
            prompt: self.prompt,
            text,
            output: self.output,
            // A `D` without a status is a command that finished with an
            // **unknown** status, and `None` is how that is said.
            exit: match self.exit {
                Some(EXIT_NO_STATUS) | None => None,
                Some(code) => Some(code),
            },
        }
    }
}

/// Applies a `D` to the command that was running.
///
/// A `D` after a `C` finishes the command with its status. A `D` after a `B`
/// and before a `C` is an **abort**: the protocol says that *"all state
/// associated with the preceding prompt and the command until its receipt
/// will be deleted"*, so the command is **dropped** and not shown as a
/// command that failed. A `D` with neither a `B` nor a `C` before it is
/// ignored, which is what the protocol says too: *"If neither
/// FTCS_COMMAND_START nor FTCS_COMMAND_EXECUTED was sent prior to
/// FTCS_COMMAND_FINISHED it should be ignored."*
fn apply_exit(
    current: &mut Option<PendingCommand>,
    done: &mut Vec<Command>,
    code: i32,
    text: String,
) {
    let Some(mut command) = current.take() else {
        return;
    };
    match command.last {
        LastMark::CommandExecuted => {
            command.exit = Some(code);
            done.push(command.into_command(text));
        }
        LastMark::CommandStart => {
            // The abort: the command is deleted.
        }
        LastMark::None => {
            // No `B` and no `C`: the `D` is ignored — and the command, which
            // is still the one that was running, stays.
            *current = Some(command);
        }
    }
}

/// One command, as the `OSC 133` marks describe it.
///
/// ## The order of the fields is not the order of the story
///
/// `prompt` is the row the prompt started on, `text` is what the user typed
/// between the `B` and the `C`, `output` is the row the output began on and
/// `exit` is the status the command finished with — `None` while it is still
/// running.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    /// The row the prompt started on.
    pub prompt: LineId,
    /// The text the user typed — the screen's content between the `B` and the
    /// `C`, without the trailing whitespace.
    pub text: String,
    /// The row the command's output began on, if the `C` has been seen.
    pub output: Option<LineId>,
    /// The status the command finished with, if it has finished.
    pub exit: Option<i32>,
}

/// One grid row.
///
/// ## Why it is public
///
/// The scrollback is now a **type of its own** ([`crate::Scrollback`]) that a
/// caller may build and read — a person who wants a million lines of history
/// has to be able to put a line into it and take it out again — and a public
/// function whose argument is a private type is a warning the compiler is
/// right to raise rather than a useful API.
///
/// The **fields** stay as they were: `cells` and `extras` are crate-internal,
/// and the row is read through the accessors below and written through the
/// setters, so that the invariants (a continuation cell has a wide cell to
/// its left, a cluster index points into `extras`) cannot be broken from
/// outside.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub(crate) cells: Vec<Cell>,
    pub(crate) extras: Vec<LineExtra>,
    /// The `OSC 133` marks the row carries.
    ///
    /// They are **on the row** and not in a side table, because a side table
    /// would hold **indices** and an index slides: the history is trimmed, the
    /// rows are re-laid, and a mark stored as an index ends up pointing at
    /// other text. The row carries its marks the way it carries "continues".
    pub(crate) marks: LineMarks,
    /// The row continues in the next one (a width wrap, not a `\n`).
    pub wrapped: bool,
    /// The row was pushed into scrollback **because of a reflow**, not because of
    /// writing.
    ///
    /// Without this mark, "bringing rows back on widening" has no basis: when
    /// the window widens, the first scrollback row is either the continuation
    /// of the first screen group (then it comes back) or something the user
    /// scrolled down to long ago (then it does not). The mark says which of the
    /// two it is, without guessing by position.
    pub(crate) from_reflow: bool,
}

impl Line {
    /// A row of `cols` blank cells.
    pub fn blank(cols: usize) -> Self {
        Line {
            cells: vec![Cell::default(); cols],
            extras: Vec::new(),
            marks: LineMarks::default(),
            wrapped: false,
            from_reflow: false,
        }
    }

    /// The cells.
    pub fn cells(&self) -> &[Cell] {
        &self.cells
    }

    /// The `OSC 133` marks the row carries.
    pub fn marks(&self) -> LineMarks {
        self.marks
    }

    /// Sets the `OSC 133` marks the row carries.
    pub fn set_marks(&mut self, marks: LineMarks) {
        self.marks = marks;
    }

    /// Cuts the row at `cols` cells: the cells after it are gone.
    ///
    /// This is the truncation of `terminal.reflow = false` — the text that
    /// does not fit the new width is **gone**, and the row is shorter.
    ///
    /// A wide character is never cut in half: the row ends **before** it,
    /// because a row whose last cell is the first half of a wide glyph is a
    /// row the renderer would draw as half a character.
    pub fn cut_to(&mut self, cols: usize) {
        if self.cells.len() <= cols {
            return;
        }
        self.cells.truncate(cols);
        if let Some(last) = self.cells.last() {
            if last.is_wide() {
                self.cells.pop();
            }
        }
    }

    /// Whether the row continues in the next one.
    pub fn is_wrapped(&self) -> bool {
        self.wrapped
    }

    /// Whether the row was pushed into the scrollback because of a reflow.
    pub fn is_from_reflow(&self) -> bool {
        self.from_reflow
    }

    /// The cluster of a cell — the character with its combining marks — if it
    /// has one.
    pub fn cluster(&self, col: u16) -> Option<&str> {
        let cell = self.cells.get(col as usize)?;
        let index = cell.extra()?;
        self.extras.get(index as usize)?.cluster.as_deref()
    }

    /// Sets the character of a cell.
    pub fn set_char(&mut self, col: u16, ch: char) {
        if let Some(cell) = self.cells.get_mut(col as usize) {
            cell.set_ch(ch);
        }
    }

    /// Sets the width of a cell — `Wide` for the first half of a glyph,
    /// `Continuation` for the second.
    pub fn set_width(&mut self, col: u16, width: CellWidth) {
        if let Some(cell) = self.cells.get_mut(col as usize) {
            cell.set_width(width);
        }
    }

    /// Sets the colours and the attributes of a cell.
    pub fn set_style(&mut self, col: u16, fg: Color, bg: Color, attrs: CellAttrs) {
        if let Some(cell) = self.cells.get_mut(col as usize) {
            cell.set_fg(fg);
            cell.set_bg(bg);
            cell.set_attrs(attrs);
        }
    }

    /// Marks the row as continuing in the next one.
    pub fn set_wrapped(&mut self, wrapped: bool) {
        self.wrapped = wrapped;
    }

    /// Marks the row as pushed into the scrollback because of a reflow.
    pub fn set_from_reflow(&mut self, from_reflow: bool) {
        self.from_reflow = from_reflow;
    }

    /// The width that is **displayed** — never wider than the window.
    pub fn visible(&self, cols: u16) -> usize {
        (self.cells.len()).min(cols as usize)
    }

    pub(crate) fn cell(&self, col: u16) -> &Cell {
        &self.cells[col as usize]
    }

    /// Whether the row shows nothing: no character, background or reverse video.
    fn is_empty_on_screen(&self) -> bool {
        self.cells
            .iter()
            .all(|c| c.is_blank() && c.bg() == Color::Default && !c.attrs().inverse())
    }

    fn cell_mut(&mut self, col: u16) -> &mut Cell {
        &mut self.cells[col as usize]
    }

    /// The cell text: the whole cluster if it has one, otherwise the base
    /// character.
    pub(crate) fn text_of(&self, col: u16) -> String {
        let c = self.cell(col);
        match c.extra().and_then(|i| self.extras.get(i as usize)) {
            Some(e) => match &e.cluster {
                Some(t) => t.to_string(),
                None => c.ch().to_string(),
            },
            None => c.ch().to_string(),
        }
    }

    /// The cell's text, **pushed into** a string.
    ///
    /// The same text [`Line::text_of`] gives, and without the **allocation**
    /// that one makes: a copy of a million lines reads eighty million cells,
    /// and a string per cell is eighty million allocations — the copy's cost
    /// was the allocations and not the rows.
    fn push_text_of(&self, col: u16, out: &mut String) {
        let c = self.cell(col);
        match c.extra().and_then(|i| self.extras.get(i as usize)) {
            Some(e) => match &e.cluster {
                Some(t) => out.push_str(t),
                None => out.push(c.ch()),
            },
            None => out.push(c.ch()),
        }
    }

    /// The text of the whole row, `upto` cells wide.
    ///
    /// A cell marked as a **continuation contributes no character**: it is the
    /// second half of a glyph from the cell to the left, so including it in the
    /// text would give "日 x" instead of "日x" — a space that exists in no
    /// character. This is exactly the place where golden tests break: the row
    /// looks correct on screen while the text for copying has a hatch.
    /// The text of the row's first `upto` cells.
    pub fn text(&self, upto: usize) -> String {
        // The row may be **shorter** than the width asked for: a placeholder
        // row (a history that could not be read) has no cells at all, and a
        // row that was cut short by a narrower window has fewer than the
        // window's width.
        let upto = upto.min(self.cells.len());
        let mut s = String::with_capacity(upto);
        for col in 0..upto {
            if self.cell(col as u16).is_continuation() {
                continue;
            }
            self.push_text_of(col as u16, &mut s);
        }
        s
    }

    /// The text of the cells `from..upto` of the row.
    ///
    /// The same rule as [`Line::text`] — a continuation contributes no
    /// character — and a **range**, because the text of a link is the run of
    /// cells that carry it and not the whole row.
    pub(crate) fn text_range(&self, from: u16, upto: u16) -> String {
        let upto = (upto as usize).min(self.cells.len());
        let mut s = String::new();
        for col in (from as usize)..upto {
            if self.cell(col as u16).is_continuation() {
                continue;
            }
            self.push_text_of(col as u16, &mut s);
        }
        s
    }

    /// The text of the cells `from..upto` of the row, **pushed into** a
    /// string.
    ///
    /// The same text [`Line::text_range`] gives, and without the string per
    /// row: a copy of a million lines reads a million rows, and a string per
    /// row is a million allocations.
    pub(crate) fn push_text_range(&self, from: u16, upto: u16, out: &mut String) {
        let upto = (upto as usize).min(self.cells.len());
        for col in (from as usize)..upto {
            if self.cell(col as u16).is_continuation() {
                continue;
            }
            self.push_text_of(col as u16, out);
        }
    }

    /// Sets the **cluster** of a cell — the character with its combining marks.
    pub fn set_cluster(&mut self, col: u16, text: String) {
        let i = col as usize;
        if self.extras.len() <= i {
            self.extras.resize(i + 1, LineExtra::default());
        }
        let e = &mut self.extras[i];
        let new = i as u32;
        e.cluster = Some(text.into_boxed_str());
        self.cells[i].set_extra(Some(new));
    }

    /// The hyperlink id of a cell — the number the grid's table knows the link
    /// under.
    ///
    /// `None` when the cell is not part of a link, or when the link it was
    /// part of has been **evicted** from the table (the oldest goes when the
    /// table is full).
    pub fn link_id(&self, col: u16) -> Option<u32> {
        let cell = self.cells.get(col as usize)?;
        let index = cell.extra()?;
        self.extras.get(index as usize)?.link
    }

    /// Sets the **hyperlink id** of a cell.
    ///
    /// The extra slot is the **column** itself, the same slot the cluster
    /// uses: a cell that has both points at one entry, and a cell that has
    /// neither points at nothing.
    ///
    /// The id is a number the grid's table knows the link under
    /// ([`crate::hyperlink::HyperlinkTable`]); a cell whose id is not in the
    /// table has **no** link.
    pub fn set_link(&mut self, col: u16, id: u32) {
        let i = col as usize;
        if self.extras.len() <= i {
            self.extras.resize(i + 1, LineExtra::default());
        }
        self.extras[i].link = Some(id);
        self.cells[i].set_extra(Some(i as u32));
    }

    fn clear_cluster(&mut self, col: u16) {
        let i = col as usize;
        if let Some(e) = self.extras.get_mut(i) {
            e.cluster = None;
        }
        // The cell keeps its extra **only** while the extra still says
        // something: a cell with a hyperlink and no cluster still points at
        // the slot that holds the link.
        let keeps_extra = self.extras.get(i).is_some_and(|e| e.link.is_some());
        if !keeps_extra {
            if let Some(c) = self.cells.get_mut(i) {
                c.set_extra(None);
            }
        }
    }

    /// Takes the hyperlink off a cell.
    fn clear_link(&mut self, col: u16) {
        let i = col as usize;
        if let Some(e) = self.extras.get_mut(i) {
            e.link = None;
        }
        let keeps_extra = self.extras.get(i).is_some_and(|e| e.cluster.is_some());
        if !keeps_extra {
            if let Some(c) = self.cells.get_mut(i) {
                c.set_extra(None);
            }
        }
    }

    /// Erases a cell: the character, the style, the cluster **and** the link.
    ///
    /// The link goes with it because an erased cell is **not** part of a link:
    /// the extra that still named one would hand the link back to the next
    /// cell written at that column — a cell that was erased and then given a
    /// combining mark would join a link it was never part of.
    pub(crate) fn erase_cell(&mut self, col: u16, bg: Color) {
        self.clear_cluster(col);
        self.clear_link(col);
        self.cell_mut(col).erase(bg);
    }

    /// Makes sure the row has at least `cols` cells.
    ///
    /// ## Why the **extras** are not padded too
    ///
    /// Because they are a `Vec<LineExtra>` — one slot per **cell** — and a
    /// slot is 16 bytes. Padding them to the row's width gives every row of
    /// the grid a second array as long as the first one, and the second one
    /// holds nothing at all: a row without a combining character needs **no**
    /// extras, and `set_cluster` grows the vector itself when a cluster is
    /// written (`self.extras.resize(i + 1, …)`).
    ///
    /// It was measured, and the difference is the size of the history: with
    /// the padding, a 44-column row costs **1632 bytes** (880 of cells, 704 of
    /// empty extras and 48 of headers); without it, **928**. The scrollback
    /// keeps 20 000 such rows plain, so the padding costs **14 MB** of a
    /// session's history for nothing.
    fn pad_to(&mut self, cols: usize) {
        if self.cells.len() < cols {
            self.cells.resize(cols, Cell::default());
        }
    }

    /// The content of the row as independent `(cell, cluster)` pairs, in
    /// reading order.
    ///
    /// Two things are **left out** here, and both matter:
    ///
    /// * **Continuations of wide cells.** They are reconstructed from the width
    ///   of the cell to the left; if they were read as separate, every wide
    ///   character would be counted twice and the row would lose a column.
    /// * **Trailing empty cells.** A row holds `cols` cells and therefore always
    ///   has spaces after the last character. Those are not content: if they
    ///   were transcribed in a reflow, a row of 4 characters at width 8 gives 8
    ///   cells, at width 3 that becomes **three** rows instead of two, the third
    ///   goes into scrollback, and `truncated_lines` counts rows the user never
    ///   saw. The trailing spaces are lost when reassembling — and that is the
    ///   intent: `less`, `man` and `vim` do not return to the hatch that the row
    ///   height created when the window widens.
    ///
    /// ## The one thing this cannot see
    ///
    /// A **space** is blank, so a space the program printed is invisible to
    /// "the last cell that carries a character". The truncation therefore drops
    /// a printed space that sits at the **end** of a row — and that is exactly
    /// where a space lands when a line wraps: `abcdefghi ` at width 10 is a
    /// full row whose tenth character is a space, and the row that follows
    /// starts with `X`.
    ///
    /// A reflow that dropped it would re-lay the line as `abcdefghiX`: the
    /// space between two words disappears because the window was resized. That
    /// is not a cosmetic difference — it is a **different text**, and it is
    /// what a person reads. [`Line::full_content`] is the other half of the
    /// answer: a row that **continues** is full, so its cells are all content.
    fn content(&self) -> Vec<(Cell, Option<Box<str>>, Option<u32>)> {
        let limit = self
            .cells
            .iter()
            .rposition(|c| !c.is_blank())
            .map_or(0, |i| i + 1);
        self.cells_upto(limit)
    }

    /// How many columns a continuing row fills: all of its cells.
    fn full_width(&self) -> usize {
        self.full_content()
            .iter()
            .map(|(c, _, _)| c.width().columns().max(1))
            .sum()
    }

    /// How many cells of the row hold **content**.
    ///
    /// The cells after the last character the program wrote are the padding
    /// the width made, and they are not text — so a command's text stops
    /// here.
    pub(crate) fn content_len(&self) -> usize {
        self.cells
            .iter()
            .rposition(|c| !c.is_blank())
            .map_or(0, |i| i + 1)
    }

    /// Every cell of the row, without the trailing truncation.
    ///
    /// For a row that **continues** on the next one: the wrap happens when a
    /// character is written into the last column, so the row is full and its
    /// last cell is a character the program wrote — a **space**, quite often.
    /// [`Line::content`] cannot see that space, and a reflow that used it
    /// would take the space out of the text.
    ///
    /// For the last row of a group it is **not** the right thing: that row ends
    /// the logical line and the cells after its last character are the padding
    /// the width created.
    fn full_content(&self) -> Vec<(Cell, Option<Box<str>>, Option<u32>)> {
        self.cells_upto(self.cells.len())
    }

    /// The first `limit` cells, as independent `(cell, cluster, link)` triples.
    ///
    /// One place, so that the two callers above cannot disagree about what a
    /// continuation is.
    fn cells_upto(&self, limit: usize) -> Vec<(Cell, Option<Box<str>>, Option<u32>)> {
        let mut out = Vec::with_capacity(limit.min(self.cells.len()));
        for c in self.cells.iter().take(limit) {
            if c.is_continuation() {
                continue;
            }
            let extra = c.extra().and_then(|x| self.extras.get(x as usize));
            let cluster = extra.and_then(|e| e.cluster.clone());
            let link = extra.and_then(|e| e.link);
            out.push((*c, cluster, link));
        }
        out
    }
}

/// The cursor position, 0-based.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Cursor {
    pub col: u16,
    pub row: u16,
}

/// The stable identity of a line.
///
/// ## Why a line needs an identity of its own
///
/// A position in the history is an **index from the oldest line**, and the
/// index of a line **slides**: the limit trims the oldest line as output
/// arrives, and every line after it moves one place nearer the front. A
/// selection or a search match stored as an index therefore slides under
/// streaming output and ends up pointing at **other text** — which is the
/// worst kind of bug, because it looks right until the moment it is copied.
///
/// The id is `dropped + the line's index from the oldest line`, where
/// `dropped` is the number of lines that have ever left the front of the
/// history ([`crate::Scrollback::dropped`]). It **never goes back**, so:
///
/// * a line that is still there keeps its id while other lines come and go;
/// * a line that was **trimmed** has an id below `dropped`, and
///   [`Grid::line`] answers `None` for it — the line is gone and says so;
/// * the **screen's** rows continue the history's numbering, so the row the
///   cursor is on and the row above it in the history are two numbers apart
///   and not two unrelated things.
///
/// ## What an id does **not** survive
///
/// A **width change** re-lays the rows: a logical line printed on three rows
/// is printed on five at a narrower width, so the ids of the rows after it
/// move. The grid therefore carries an **epoch**
/// ([`Grid::reflow_epoch`]) that is bumped by every re-lay, and a selection
/// or a set of matches taken under another epoch is **dropped** rather than
/// applied to text that has moved.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct LineId(pub u64);

impl LineId {
    /// The id as a plain number.
    pub fn as_u64(self) -> u64 {
        self.0
    }
}

impl std::fmt::Display for LineId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "#{}", self.0)
    }
}

/// What `resize` actually did.
///
/// It exists so that the caller can **measure**.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct ReflowReport {
    /// The logical rows that were re-merged on widening.
    pub merging_wrap_groups: usize,
    /// The rows with part of their content outside the current window width.
    pub truncated_lines: usize,
    /// The rows relayed — each time the content moved to a new row.
    pub relay_rows: usize,
    /// The rows brought back from scrollback on widening.
    pub restored_from_scrollback: usize,
}

/// The currently active graphic style (the SGR accumulator).
#[derive(Clone, Copy, Debug)]
struct Style {
    attrs: CellAttrs,
    fg: Color,
    bg: Color,
    ul: Color,
}

impl Default for Style {
    fn default() -> Self {
        Style {
            attrs: CellAttrs::NONE,
            fg: Color::Default,
            bg: Color::Default,
            ul: Color::Default,
        }
    }
}

/// Everything `DECSC` saves (`ESC 7` / `CSI s`).
#[derive(Clone, Copy, Debug)]
struct Saved {
    cursor: Cursor,
    style: Style,
    origin: bool,
    pending_wrap: bool,
}

/// A cursor position on the shell's screen while its rows are re-laid.
#[derive(Clone, Copy)]
struct Anchor {
    row: usize,
    col: usize,
    pending: bool,
}

/// The terminal grid with scrolling.
pub struct Grid {
    cols: u16,
    rows: u16,
    primary: Vec<Line>,
    alt: Vec<Line>,
    /// The history: the hot lines, the compressed blocks and the spill file.
    ///
    /// It is a **type of its own** ([`crate::Scrollback`]) and not a
    /// `VecDeque<Line>`, because a million lines of plain rows are 2.9 GB —
    /// see the module's own header for the measurement.
    scrollback: crate::scrollback::Scrollback,
    /// Whether a width change **re-lays** the rows or **truncates** them.
    ///
    /// The schema's `terminal.reflow`: `true` (the default) re-lays the rows
    /// so that a line printed at 80 columns is whole again at 120, and
    /// `false` cuts them at the new width.
    reflow_enabled: bool,
    /// Whether the host repaints the screen itself after a resize.
    host_repaints: bool,
    /// The width the shell's screen is still laid at, while a repainting host
    /// shows the alternate screen over it.
    shell_cols_behind: Option<u16>,
    /// How far the **viewport** is scrolled back, in lines. `0` is the live bottom.
    ///
    /// ## Why this is a number and not a moving of the lines
    ///
    /// [`Grid::scroll_up`] removes lines from the **top** of the screen and appends them to
    /// the scrollback — which is right for what the **parser** does when the shell scrolls,
    /// and wrong for what a **wheel** does. A wheel does not take the screen apart; it moves a
    /// window over the history, and scrolling back down has to bring the same lines back.
    /// With `scroll_up`/`scroll_down` as the only primitives, scroll up then scroll down
    /// returns **blank lines** — which is what `scroll_down` inserts.
    viewport_top: usize,
    /// Lines pushed into the scrollback, less those a resize took back: `scrolled_total + row`
    /// is a row's absolute line, which is how an inline image stays on its text.
    scrolled_total: u64,
    /// Bumped whenever the screen's pictures must go: `ED 2`/`ED 3`, `RIS`, an alt-screen switch.
    image_epoch: u64,
    /// Lines that arrived while the view was away from the bottom. `0` at the bottom.
    ///
    /// ## Why a count and not a boolean
    ///
    /// Because the next thing a person needs is the **number**: A boolean would have
    /// to be turned into a number at the only place that knows it, which is the same
    /// place that would then have to keep the count anyway.
    unseen: usize,
    /// What a pushed line does to the viewport.
    output_scroll: OutputScroll,
    /// The first and last row of the scroll region, 0-based and inclusive.
    top: usize,
    bottom: usize,
    cursor: Cursor,
    /// The saved cursor of the screen that is shown.
    saved: Option<Saved>,
    /// The saved cursor of the screen that is not shown: each screen has its
    /// own, so a full-screen program cannot overwrite the shell's.
    saved_hidden: Option<Saved>,
    modes: Modes,
    palette: Palette,
    tab_stops: Vec<bool>,
    style: Style,
    /// The deferred wrap: the cursor is in the last column and the next character
    /// moves to the next row.
    pending_wrap: bool,
    last_printed: char,
    /// The title from `OSC 0` / `OSC 2`.
    pub title: String,
    /// The links a program has opened (`OSC 8`), by the id a cell carries.
    ///
    /// The table is **capped** (`terminal.hyperlink_table_max`) and the oldest
    /// entry is evicted when it is full: the table is untrusted input, and a
    /// program that emits a million distinct links must not be able to make
    /// the terminal allocate a million strings.
    links: crate::hyperlink::HyperlinkTable,
    /// The link the program is **in** — the one the next written cell joins.
    ///
    /// `OSC 8 ; ; URI ST` opens one and `OSC 8 ; ; ST` closes it, so this is
    /// the state between the two.
    current_link: Option<u32>,
    /// The working directory the program reported (`OSC 7`).
    cwd: Option<crate::cwd::Cwd>,
    /// How many lines may carry `OSC 133` marks at most.
    ///
    /// The schema's `terminal.shell_marks_max`. `0` means **no marks at
    /// all**: a program that emits `OSC 133` then costs nothing, and the
    /// bound is the reason the feature is safe against a hostile stream.
    shell_marks_max: usize,
    /// Where the search for the **oldest** marked line starts.
    ///
    /// It is a [`LineId`] and not an index, because an index slides when the
    /// history is trimmed and the id does not. It is `None` after a width
    /// change, because a re-lay moves the rows and the id with them.
    marked_cursor: Option<LineId>,
    /// What changed since the region was last taken.
    ///
    /// It is a **public field** and not a getter because because a renderer reads it on every frame; taking it is the
    /// method (`take_damage`), because reading it must not consume it.
    ///
    /// Every operation that writes a visible cell, erases one or moves whole
    /// rows updates this. An operation that only moves the cursor, changes a
    /// style or touches the scrollback deliberately does **not**: the cursor and
    /// the palette are the renderer's own state, and a region that is larger
    /// than the truth is wasted work.
    pub damage: DamageRegion,
}

impl Grid {
    /// A new grid `cols` × `rows` with the default scrollback limit.
    pub fn new(cols: u16, rows: u16) -> Self {
        Grid::with_scrollback(cols, rows, crate::DEFAULT_SCROLLBACK_LINES)
    }

    /// A new grid with an explicit scrollback limit. `0` means "unbounded".
    pub fn with_scrollback(cols: u16, rows: u16, limit: usize) -> Self {
        Self::with_scrollback_config(
            cols,
            rows,
            crate::scrollback::ScrollbackConfig::with_limit(limit),
        )
    }

    /// A new grid whose scrollback has the given **shape**.
    ///
    /// The four numbers (the limit, the hot lines, the block size and the
    /// memory limit) are the schema's, and they arrive together — see
    /// [`crate::ScrollbackConfig`].
    pub fn with_scrollback_config(
        cols: u16,
        rows: u16,
        scrollback: crate::scrollback::ScrollbackConfig,
    ) -> Self {
        let cols = cols.max(1);
        let rows = rows.max(1);
        Grid {
            cols,
            rows,
            primary: vec![Line::blank(cols as usize); rows as usize],
            alt: vec![Line::blank(cols as usize); rows as usize],
            scrollback: {
                // The history starts out at the grid's own width (see
                // `Scrollback::start_at_width`).
                let mut history = crate::scrollback::Scrollback::new(scrollback);
                history.start_at_width(cols);
                history
            },
            reflow_enabled: true,
            host_repaints: false,
            shell_cols_behind: None,
            viewport_top: 0,
            scrolled_total: 0,
            image_epoch: 0,
            unseen: 0,
            output_scroll: OutputScroll::default(),
            top: 0,
            bottom: rows as usize - 1,
            cursor: Cursor::default(),
            saved: None,
            saved_hidden: None,
            modes: Modes::default(),
            palette: Palette::default(),
            tab_stops: default_tab_stops(cols as usize),
            style: Style::default(),
            pending_wrap: false,
            last_printed: ' ',
            title: String::new(),
            links: crate::hyperlink::HyperlinkTable::new(crate::hyperlink::DEFAULT_TABLE_MAX),
            current_link: None,
            cwd: None,
            shell_marks_max: crate::DEFAULT_SHELL_MARKS_MAX,
            marked_cursor: None,
            damage: DamageRegion::None,
        }
    }

    // ------------------------------------------------------------ reading ----

    pub fn size(&self) -> Size {
        Size {
            cols: self.cols,
            rows: self.rows,
        }
    }

    pub fn cols(&self) -> u16 {
        self.cols
    }

    pub fn rows(&self) -> u16 {
        self.rows
    }

    pub fn cursor(&self) -> Cursor {
        self.cursor
    }

    /// Lines ever pushed into the scrollback; `scrolled_total() + row` is a row's absolute line.
    pub fn scrolled_total(&self) -> u64 {
        self.scrolled_total
    }

    /// A counter that moves whenever inline images must be erased (`ED 2`/`3`, `RIS`, alt screen).
    pub fn image_epoch(&self) -> u64 {
        self.image_epoch
    }

    /// Whether the deferred wrap is set.
    pub fn pending_wrap(&self) -> bool {
        self.pending_wrap
    }

    pub fn modes(&self) -> &Modes {
        &self.modes
    }

    pub fn palette(&self) -> &Palette {
        &self.palette
    }

    pub fn palette_mut(&mut self) -> &mut Palette {
        &mut self.palette
    }

    /// The scroll region, 0-based and inclusive.
    pub fn scroll_region(&self) -> (usize, usize) {
        (self.top, self.bottom)
    }

    /// The number of lines in the scrollback.
    pub fn scrollback_len(&self) -> usize {
        self.scrollback.len()
    }

    /// The scrollback itself — for the questions the grid does not answer.
    ///
    /// The bytes it holds, the file it spills into and the last thing that
    /// went wrong are the window's business, and the window cannot reach them
    /// through the grid's own methods.
    pub fn scrollback(&self) -> &crate::scrollback::Scrollback {
        &self.scrollback
    }

    // ------------------------------------------------------------ line ids ----

    /// The stable id of the line at `index`, counted from the oldest line the
    /// terminal still has.
    ///
    /// The **history's** rows come first (the oldest at `0`) and the
    /// **screen's** rows after them, so `line_id_of(scrollback_len())` is the
    /// id of the screen's first row.
    ///
    /// The id does not slide: a line that is trimmed does not move the ids of
    /// the lines that are still there.
    pub fn line_id_of(&self, index: usize) -> LineId {
        LineId(self.scrollback.dropped() + index as u64)
    }

    /// The id of the **oldest** line the terminal still has.
    ///
    /// Every id below this one is gone: the line was trimmed, or the history
    /// was cleared.
    pub fn first_line_id(&self) -> LineId {
        LineId(self.scrollback.dropped())
    }

    /// The line with that id, if it is still there.
    ///
    /// `None` for an id that is **older** than the oldest line the terminal
    /// has (the line was trimmed or the history was cleared) and for an id
    /// that is past the end (the line was never there).
    ///
    /// The answer is the **same line** for as long as the line is there: a
    /// line that is pushed out of the screen and into the history keeps its
    /// id, and so does a line that stays on the screen while the history is
    /// trimmed around it.
    pub fn line(&self, id: LineId) -> Option<Cow<'_, Line>> {
        let dropped = self.scrollback.dropped();
        if id.0 < dropped {
            // Older than the oldest line there is: it is gone.
            return None;
        }
        let relative = (id.0 - dropped) as usize;
        let history = self.scrollback_len();
        if relative < history {
            // The history: the oldest line first.
            self.scrollback.get(relative)
        } else {
            // The screen: the rows continue the history's numbering.
            let row = relative - history;
            self.lines().get(row).map(Cow::Borrowed)
        }
    }

    /// The rows of the terminal between two **relative** indexes, **newest
    /// first**, each handed to `f` **by reference**.
    ///
    /// ## What a relative index is
    ///
    /// The **history's** rows come first (the oldest at `0`) and the
    /// **screen's** rows after them — the same order [`Grid::line_id_of`]
    /// numbers them in.
    ///
    /// ## Why one walk and not a row at a time
    ///
    /// The rows of a selection and the rows a command list reads are
    /// **consecutive**, and reading them one at a time is a lookup per row —
    /// and a lookup that has to decode the block a row is in decodes it again
    /// for the next row. This walk goes through the rows **once** and hands
    /// them over **by reference**, so a copy of a million lines does not copy
    /// a million rows twice.
    pub fn for_each_row_rev(&self, first: usize, last: usize, mut f: impl FnMut(usize, &Line)) {
        self.for_each_row_rev_until(first, last, |rel, line| {
            f(rel, line);
            true
        });
    }

    /// The rows of the terminal between two **relative** indexes, **newest
    /// first**, and the walk **stops** when the closure says so.
    ///
    /// The closure answers `false` to stop the walk. A **bounded** copy needs
    /// it: the walk that reads the rows of a selection must stop as soon as
    /// the size passes the limit, and a walk that went on would decode every
    /// block of the history — the very cost the bound exists to avoid.
    ///
    /// The rows are handed over **by reference**, as
    /// [`Grid::for_each_row_rev`] hands them over.
    pub fn for_each_row_rev_until(
        &self,
        first: usize,
        last: usize,
        mut f: impl FnMut(usize, &Line) -> bool,
    ) {
        let history = self.scrollback_len();
        // The screen's rows are the newest, so they come first.
        if last >= history {
            let screen_rows = self.lines().len();
            let hi = last.min(history + screen_rows.saturating_sub(1));
            let lo = first.max(history);
            let mut rel = hi;
            while rel >= lo {
                if let Some(line) = self.lines().get(rel - history) {
                    if !f(rel, line) {
                        return;
                    }
                }
                if rel == 0 {
                    break;
                }
                rel -= 1;
            }
        }
        // The history's rows, through the scrollback's own walk.
        if first < history && history > 0 {
            let hi = last.min(history - 1);
            let lo = first;
            self.scrollback
                .for_each_row_rev_until(hi, lo, |rel, line| f(rel, line));
        }
    }

    /// The epoch: the counter that says **"the rows are not the rows they
    /// were"**.
    ///
    /// It is bumped by every **width change** (the rows are re-laid, so the
    /// ids of the rows after the re-laid ones move) and by every **re-lay of
    /// the history**, and a selection or a set of matches taken under another
    /// epoch is dropped rather than applied to other text.
    ///
    /// The counter lives in the scrollback, because the scrollback is where
    /// the re-lays happen; the grid bumps it for the events that are its own
    /// (a width change and the alternate screen).
    pub fn reflow_epoch(&self) -> u32 {
        self.scrollback.epoch()
    }

    /// How far the viewport is scrolled back, in lines. `0` is the live bottom.
    pub fn viewport_top(&self) -> usize {
        self.viewport_top
    }

    /// Whether the viewport is away from the live bottom.
    pub fn is_scrolled_back(&self) -> bool {
        self.viewport_top > 0
    }

    /// What a pushed line does to the viewport.
    pub fn output_scroll(&self) -> OutputScroll {
        self.output_scroll
    }

    /// Whether new output follows the bottom or holds the reader's place.
    ///
    /// Read by the grid at **push** time, which is why it is set once rather
    /// than consulted per frame: a window that changed its mind every frame
    /// would have to decide per line, and the decision belongs to the line.
    pub fn set_output_scroll(&mut self, mode: OutputScroll) {
        self.output_scroll = mode;
    }

    /// Lines that arrived since the view left the bottom. `0` at the bottom.
    ///
    /// Counted in [`Grid::push_scrollback`], and cleared by every path that
    /// brings the view home — including [`Grid::scroll_by`] home, because a
    /// person who scrolled down to the bottom **has** seen the output.
    pub fn unseen_lines(&self) -> usize {
        self.unseen
    }

    /// Keeps `viewport_top` inside the history that exists.
    ///
    /// Two things shorten the history under a fixed offset: the scrollback limit
    /// trimming its oldest line, and a resize taking lines back onto the screen.
    /// Either one can leave `viewport_top`
    /// pointing past the end, and `line_at_viewport` then reads `None` — a
    /// scrolled-back window drawing **blank rows** for a history it still has.
    fn clamp_viewport(&mut self) {
        self.viewport_top = self.viewport_top.min(self.scrollback_len());
    }

    /// Moves the viewport by `lines`. Whether it moved.
    ///
    /// Positive is **towards older** output, which is what a wheel pushed away does.
    ///
    /// ## Clamped, and why a `scroll_up` on an empty scrollback is still allowed
    ///
    /// The clamp is `0..=scrollback_len()`, and the top end is what stops a wheel from
    /// scrolling past the oldest line the terminal still has. The bottom end is what brings
    /// the viewport home.
    ///
    /// Scrolling up when `scrollback_len() == 0` is a **no-op**, and not an error: there is
    /// nothing above the screen to show. A wheel that did nothing is correct; a wheel that
    /// invented blank history would be worse.
    pub fn scroll_by(&mut self, lines: i64) -> bool {
        // **A full-screen program owns the screen.** `vim`, `htop` and `top` have already
        // drawn their whole interface, and the history behind them belongs to the shell that
        // will get the screen back. Scrolling it would slide the program's output under its
        // own frame — and because `scrollback_len()` is the **primary** buffer's history and
        // it survives the alt screen, a naive clamp would happily allow 26 lines of it.
        //
        // Caught by `tests/viewport.rs`, which asserted that entering the alt screen leaves no
        // scrollback to scroll into and got 26.
        if self.modes.alt_screen {
            self.viewport_top = 0;
            self.unseen = 0;
            return false;
        }
        let len = self.scrollback_len();
        let next = if lines >= 0 {
            // **No `.min(usize::MAX as i64)` here**, and the reason is the sharpest bug this
            // file has had. `usize::MAX as i64` is **-1**: the cast wraps, because `usize::MAX`
            // is 18 446 744 073 709 551 615 and `i64::MAX` is 9 223 372 036 854 775 807. So
            // `lines.min(-1)` returned `-1` for **every** positive scroll, `-1 as usize` is
            // 18 quintillion, and `viewport_top.saturating_add` of that clamped straight to the
            // end of the history.
            //
            // `scroll_by(4)` on a 13-line history set `viewport_top` to **13**. Every wheel
            // notch jumped to the oldest line the terminal had, which is a scrollback nobody
            // can read and cannot get back from.
            //
            // The clamp was written to be a no-op safety limit and was instead the whole
            // behaviour. A cast between signed and unsigned is not a clamp, and the way to
            // keep that from coming back is to write the arithmetic so there is nothing to
            // clamp: `lines` is already `>= 0` on this branch.
            self.viewport_top.saturating_add(lines as usize)
        } else {
            // `unsigned_abs` and not `-lines`: `i64::MIN`'s negation overflows, and a panicking
            // debug build is a different behaviour from a release one.
            self.viewport_top
                .saturating_sub(lines.unsigned_abs() as usize)
        };
        let clamped = next.min(len);
        let moved = clamped != self.viewport_top;
        self.viewport_top = clamped;
        // At the bottom nothing is "unseen" any more: a person who scrolled down to the live
        // edge has the output in front of them. Scrolling **down** does not forget it, which is
        // why this is `clamped == 0` and not `lines < 0`.
        if clamped == 0 {
            self.unseen = 0;
        }
        moved
    }

    /// Brings the viewport home, as a keystroke does.
    ///
    /// Returns whether it moved, so a caller can ask for a frame.
    pub fn scroll_to_bottom(&mut self) -> bool {
        let moved = self.viewport_top != 0;
        self.viewport_top = 0;
        self.unseen = 0;
        moved
    }

    /// The line visible at `row`, reading **through** the viewport.
    ///
    /// `pub(crate)` and not `pub`: it returns a [`Line`], which is deliberately private, and a
    /// public function returning a private type is a warning the compiler is right to raise
    /// rather than a useful API. [`Grid::viewport_row_text`] is the public question, one layer
    /// up, and it is what a caller outside this crate wants.
    ///
    /// `None` for a row that does not exist, which a window smaller than the grid can produce
    /// — `winit` sends a `Resized` of 1x1 while a window is being mapped, and a renderer that
    /// indexed blindly would read out of bounds.
    ///
    /// The arithmetic: the viewport shows the **last** `viewport_top` scrollback lines above
    /// the live screen, so a row that is `viewport_top` lines or more from the bottom comes
    /// from the scrollback's tail.
    pub(crate) fn line_at_viewport(&self, row: usize) -> Option<Cow<'_, Line>> {
        if self.viewport_top == 0 {
            return self.lines().get(row).map(Cow::Borrowed);
        }
        let back = self.viewport_top.min(self.scrollback_len());
        if row < back {
            let from_end = back - row;
            // `len() - from_end` is the index of the `from_end`-th line from the
            // **end**, which is what a viewport near the top of the history wants.
            let index = self.scrollback.len().checked_sub(from_end)?;
            self.scrollback.get(index)
        } else {
            self.lines().get(row - back).map(Cow::Borrowed)
        }
    }

    /// The text of the row visible at `row`.
    ///
    /// Reads **through the viewport**, so copying a row copies what is on screen. A copy that
    /// read the live screen while the viewport was scrolled back would copy text the person
    /// cannot see — which is the sort of thing that is only noticed when it has already been
    /// pasted somewhere.
    pub fn viewport_row_text(&self, row: u16) -> String {
        let Some(line) = self.line_at_viewport(row as usize) else {
            return String::new();
        };
        line.text(line.visible(self.cols))
    }

    /// Whether the row visible at `row` **continues in the next one** — a width
    /// wrap, not a `\n`.
    ///
    /// **Through the viewport**, like [`Self::viewport_row_text`]: a URL that is
    /// on the screen is found in the row the pointer is over, and a row of
    /// history that is not on the screen is not a row a person can point at.
    ///
    /// It exists because a URL a program printed across the end of a row is
    /// **one** URL and not two, and finding it whole needs to know which rows a
    /// wrap continues across. The highlighter cannot use it — it matches one row
    /// at a time on purpose — so this is the only place the flag is asked for.
    pub fn viewport_row_is_wrapped(&self, row: u16) -> bool {
        self.line_at_viewport(row as usize)
            .is_some_and(|l| l.wrapped)
    }

    /// The configured scrollback limit (`0` = unbounded).
    pub fn scrollback_limit(&self) -> usize {
        self.scrollback.config().limit
    }

    /// Throws the scrollback away, and reports how many lines went.
    ///
    /// ## Why it returns the count
    ///
    /// So the caller can say something. A "clear" that reports nothing is the button
    /// whose effect a person cannot verify, and this project keeps finding those: the
    /// menu item that does nothing, the panel that does not refresh. The count is what
    /// the status strip puts in front of the person.
    ///
    /// **Only the history.** The visible screen is left alone: this is
    /// "View → Clear scrollback", and a person who presses it expects the screen to
    /// stay and the history above it to go. Clearing the screen as well would be a
    /// second, unasked-for effect.
    pub fn clear_scrollback(&mut self) -> usize {
        let n = self.scrollback.clear();
        // The history this view was anchored to is gone, so the offset into it is meaningless:
        // left alone, `viewport_top` would be clamped by the next push and the view would appear
        // to jump down the history on the next line the shell prints.
        self.viewport_top = 0;
        self.unseen = 0;
        n
    }

    pub fn scrollback_text(&self) -> String {
        let mut s = String::new();
        for (i, l) in self.scrollback.iter().enumerate() {
            if i > 0 {
                s.push('\n');
            }
            s.push_str(l.text(l.visible(self.cols)).trim_end());
        }
        s
    }

    fn lines(&self) -> &Vec<Line> {
        if self.modes.alt_screen {
            &self.alt
        } else {
            &self.primary
        }
    }

    fn lines_mut(&mut self) -> &mut Vec<Line> {
        if self.modes.alt_screen {
            &mut self.alt
        } else {
            &mut self.primary
        }
    }

    /// A cell of a visible row, if it exists.
    pub fn cell(&self, row: u16, col: u16) -> Option<&Cell> {
        let l = self.lines().get(row as usize)?;
        if col as usize >= l.visible(self.cols) {
            return None;
        }
        Some(l.cell(col))
    }

    /// The text of one visible row, without trimming.
    pub fn row_text(&self, row: u16) -> String {
        match self.lines().get(row as usize) {
            Some(l) => l.text(l.visible(self.cols)),
            None => String::new(),
        }
    }

    /// The text of a cell, including combining characters.
    pub fn cell_text(&self, row: u16, col: u16) -> Option<String> {
        let l = self.lines().get(row as usize)?;
        if col as usize >= l.visible(self.cols) {
            return None;
        }
        Some(l.text_of(col))
    }

    // ----------------------------------------------------------- hyperlinks ----

    /// The table of the links a program has opened.
    pub fn links(&self) -> &crate::hyperlink::HyperlinkTable {
        &self.links
    }

    /// How many links the table holds at most.
    ///
    /// `terminal.hyperlink_table_max` — the table is untrusted input and a
    /// program that emits a million distinct links must not be able to make
    /// the terminal grow without a bound.
    pub fn set_hyperlink_table_max(&mut self, max: usize) {
        self.links.set_max(max);
    }

    /// Opens a hyperlink (`OSC 8 ; params ; URI ST`).
    ///
    /// The cells that are written from now on carry this link, until
    /// [`Grid::close_link`] is called.
    pub fn open_link(&mut self, url: impl Into<String>, id_param: impl Into<String>) -> u32 {
        let id = self.links.insert(url, id_param);
        self.current_link = if id == 0 { None } else { Some(id) };
        id
    }

    /// Closes the hyperlink (`OSC 8 ; ; ST`).
    pub fn close_link(&mut self) {
        self.current_link = None;
    }

    /// The link the program is in, if it is in one.
    pub fn current_link(&self) -> Option<u32> {
        self.current_link
    }

    /// The link at the **visible** cell `(row, col)`.
    ///
    /// The row is a **viewport** row: a person can only point at what is on
    /// the screen, and the rows of the history that are not on the screen are
    /// not rows a person can point at. It is the same rule
    /// [`Grid::viewport_row_text`] follows, and the reason the URL beside it
    /// ([`crate::url::at_visual_cell`]) reads through the viewport too.
    pub fn link_at(&self, row: u16, col: u16) -> Option<&crate::hyperlink::Link> {
        let line = self.line_at_viewport(row as usize)?;
        let id = line.link_id(col)?;
        self.links.get(id)
    }

    /// The link at the cell `(row, col)` of the **live** screen.
    ///
    /// The same question as [`Grid::link_at`] and not the same answer: the
    /// live screen is what the program is writing into, and the viewport is
    /// what the person is looking at.
    pub fn live_link_at(&self, row: u16, col: u16) -> Option<&crate::hyperlink::Link> {
        let line = self.lines().get(row as usize)?;
        let id = line.link_id(col)?;
        self.links.get(id)
    }

    /// The id of the link at the **visible** cell `(row, col)`.
    pub fn link_id_at(&self, row: u16, col: u16) -> Option<u32> {
        let line = self.line_at_viewport(row as usize)?;
        line.link_id(col)
    }

    /// The link at the **visible** cell `(row, col)` and the text it covers.
    ///
    /// The text is the **whole span** of the link: the run of cells that
    /// carry it, and — when the link runs across the end of a row — the rows
    /// the wrap continues into. A person reads the whole of it, and the
    /// phishing check (`crate::url::link_text_mismatch`) is about the text the
    /// person sees.
    pub fn link_at_with_text(
        &self,
        row: u16,
        col: u16,
    ) -> Option<(&crate::hyperlink::Link, String)> {
        let line = self.line_at_viewport(row as usize)?;
        let id = line.link_id(col)?;
        let link = self.links.get(id)?;
        let text = self.link_text(row, col, id);
        Some((link, text))
    }

    /// The text the link `id` covers, from the cell `(row, col)` outwards.
    fn link_text(&self, row: u16, col: u16, id: u32) -> String {
        let mut text = String::new();
        let Some(line) = self.line_at_viewport(row as usize) else {
            return text;
        };
        // The run of cells that carry the link, in this row.
        let mut first = col;
        while first > 0 && line.link_id(first - 1) == Some(id) {
            first -= 1;
        }
        let mut last = col;
        while line.link_id(last + 1) == Some(id) {
            last += 1;
        }
        text.push_str(&line.text_range(first, last + 1));
        // The rows a wrap continues across, while the link goes on.
        let mut r = row;
        while self.viewport_row_is_wrapped(r) {
            r += 1;
            let Some(next) = self.line_at_viewport(r as usize) else {
                break;
            };
            if next.link_id(0) != Some(id) {
                break;
            }
            let mut last = 0u16;
            while next.link_id(last + 1) == Some(id) {
                last += 1;
            }
            text.push_str(&next.text_range(0, last + 1));
        }
        text
    }

    /// The working directory the program reported (`OSC 7`).
    pub fn cwd(&self) -> Option<&crate::cwd::Cwd> {
        self.cwd.as_ref()
    }

    /// Records the working directory the program reported (`OSC 7`).
    pub fn set_cwd(&mut self, cwd: Option<crate::cwd::Cwd>) {
        self.cwd = cwd;
    }

    // ------------------------------------------------------ the shell marks ----

    /// How many lines may carry `OSC 133` marks at most.
    ///
    /// The schema's `terminal.shell_marks_max`. `0` means **no marks at
    /// all** — a program that emits `OSC 133` then costs nothing, which is
    /// the point of the bound.
    pub fn shell_marks_max(&self) -> usize {
        self.shell_marks_max
    }

    /// Sets how many lines may carry `OSC 133` marks at most.
    pub fn set_shell_marks_max(&mut self, max: usize) {
        self.shell_marks_max = max;
    }

    /// Puts an `OSC 133` mark on the cursor's row.
    ///
    /// ## What it does **not** do
    ///
    /// It does not touch the **alternate screen**: a full-screen program is
    /// not a shell, and a prompt inside `vim` is not a prompt.
    ///
    /// It does not write the mark on the cursor's row when that row is in
    /// the middle of a wrapped line: the mark goes on the **first** row of
    /// the row's logical line, so that a prompt that wrapped over three rows
    /// has its command's start measured from the first of them — and so that
    /// a width change, which re-lays the rows, has one place to keep the
    /// marks.
    pub fn apply_shell_mark(&mut self, mark: ShellMark) {
        if self.modes.alt_screen || self.shell_marks_max == 0 {
            return;
        }
        let row = self.cursor.row as usize;
        if row >= self.primary.len() {
            return;
        }
        let base = self.mark_base_row(row);
        // The bound: at most `shell_marks_max` lines may carry marks, and
        // the **oldest** marks are the ones that go when the bound is
        // reached. A hostile stream of `OSC 133` therefore costs a bounded
        // amount of memory.
        //
        // The bound is on the number of **lines** that carry marks, so a
        // mark on a line that already carries one costs nothing: the row is
        // counted already.
        let already_marked = !self.primary[base].marks.is_empty();
        if !already_marked && self.marked_line_count() >= self.shell_marks_max {
            self.clear_oldest_mark();
        }
        let offset = self.mark_offset(base, row, self.cursor.col);
        let line = &mut self.primary[base];
        match mark {
            ShellMark::Prompt => line.marks.prompt = true,
            ShellMark::CommandStart => line.marks.command_col = Some(offset),
            ShellMark::CommandOutput => line.marks.output = true,
            ShellMark::CommandFinished(status) => {
                line.marks.exit = Some(status.unwrap_or(EXIT_NO_STATUS));
            }
        }
    }

    /// The first row of the logical line the row belongs to.
    ///
    /// The logical line is the run of rows a `\n` did not end: a row whose
    /// predecessor is `wrapped` continues it. The search stops at the
    /// screen's first row, because the row before it may be in the history —
    /// and a mark on a history row would have to be written into a
    /// compressed block, which is a cost the mark does not earn.
    fn mark_base_row(&self, row: usize) -> usize {
        let mut base = row;
        while base > 0 && self.primary[base - 1].is_wrapped() {
            base -= 1;
        }
        base
    }

    /// How many cells from the base row's start the cursor's column is.
    ///
    /// The offset is in **cells**, not in characters: a wide character is two
    /// cells and one character, and an offset that counted characters would
    /// point at the wrong cell of a row that holds one.
    fn mark_offset(&self, base: usize, row: usize, col: u16) -> u16 {
        let mut offset: u32 = 0;
        for r in base..row {
            offset += self.primary[r].cells().len() as u32;
        }
        // A logical line longer than 65 535 cells cannot be addressed by a
        // `u16` offset; the offset is clamped rather than wrapped, because a
        // wrapped offset would point at the wrong cell.
        (offset + u32::from(col)).min(u32::from(u16::MAX)) as u16
    }

    /// How many lines carry marks at the moment.
    ///
    /// The history's own count and the screen's rows. The screen is counted
    /// by walking its rows, which is a handful of them; the history's count
    /// is kept by the history itself, because a line that is trimmed out of
    /// it takes its marks with it and the grid never sees it go.
    fn marked_line_count(&self) -> usize {
        let screen = self.primary.iter().filter(|l| !l.marks.is_empty()).count();
        screen + self.scrollback.marked_lines()
    }

    /// Clears the marks of the **oldest** line that carries any.
    ///
    /// The search starts where the last one stopped, so the cost is the
    /// distance between two marked lines and not the size of the history.
    /// The cursor is a [`LineId`] and not an index, because an index slides
    /// when the history is trimmed and the id does not.
    fn clear_oldest_mark(&mut self) -> bool {
        let history = self.scrollback_len();
        let start = match self.marked_cursor {
            Some(id) => id.0.saturating_sub(self.scrollback.dropped()) as usize,
            None => 0,
        };
        for index in start..(history + self.primary.len()) {
            let marked = if index < history {
                self.scrollback
                    .get(index)
                    .map(|l| !l.marks().is_empty())
                    .unwrap_or(false)
            } else {
                !self.primary[index - history].marks.is_empty()
            };
            if !marked {
                continue;
            }
            let cleared = if index < history {
                self.scrollback.clear_marks(index)
            } else {
                self.primary[index - history].marks = LineMarks::default();
                true
            };
            if !cleared {
                continue;
            }
            // The next search starts after this line.
            self.marked_cursor = Some(LineId(self.scrollback.dropped() + index as u64 + 1));
            return true;
        }
        // Nothing carries marks any more: the search starts at the beginning
        // next time.
        self.marked_cursor = None;
        false
    }

    /// The commands the `OSC 133` marks describe, **newest first**.
    ///
    /// ## The order of the marks inside one row
    ///
    /// A row can carry several marks, and the order they are read in is the
    /// order the protocol's own state machine needs:
    ///
    /// * the `D` of a row that also carries an `A` belongs to the **previous**
    ///   command — the `D` was sent before the next prompt was printed, and
    ///   the two landed on the same row;
    /// * the `A` starts a command, so it is read **before** the `B` of the
    ///   same row (a prompt and the command typed at it are on one row);
    /// * the `B` is read before the `D` of the same row, because a `D`
    ///   after a `B` and before a `C` is an **abort** — the protocol says so:
    ///   *"This command may be sent after FTCS_COMMAND_START to indicate
    ///   that a command was aborted. All state associated with the preceding
    ///   prompt and the command until its receipt will be deleted."*
    pub fn commands(&self) -> Vec<Command> {
        let history = self.scrollback_len();
        let total = history + self.lines().len();
        // The rows are read **once**, through the one walk, and the marks are
        // kept — the marks are what the state machine below reads, and the
        // rows themselves are read again only for the few rows a command's
        // text is on.
        let mut rows: Vec<(usize, LineMarks)> = Vec::new();
        if total > 0 {
            self.for_each_row_rev(0, total - 1, |index, line| {
                rows.push((index, line.marks()));
            });
        }
        // The walk hands the rows over newest first; the state machine reads
        // them oldest first, because a command's marks follow one another in
        // the order they were printed.
        rows.reverse();
        let mut done: Vec<Command> = Vec::new();
        let mut current: Option<PendingCommand> = None;
        for (index, marks) in rows {
            let id = LineId(self.scrollback.dropped() + index as u64);
            // The `D`, when the row carries an `A` as well: it belongs to the
            // command that was running before this row's prompt.
            if let Some(code) = marks.exit {
                if marks.prompt {
                    let text = self.pending_text(current.as_ref());
                    apply_exit(&mut current, &mut done, code, text);
                }
            }
            // The `A`: a new command.
            if marks.prompt {
                if let Some(finished) = current.take() {
                    let text = self.pending_text(Some(&finished));
                    done.push(finished.into_command(text));
                }
                current = Some(PendingCommand {
                    prompt: id,
                    base: index,
                    offset: 0,
                    output: None,
                    exit: None,
                    last: LastMark::None,
                });
            }
            // The `B`: the command's text starts here.
            if let Some(col) = marks.command_col {
                if let Some(c) = current.as_mut() {
                    c.base = index;
                    c.offset = col;
                    c.last = LastMark::CommandStart;
                }
            }
            // The `C`: the output starts here.
            if marks.output {
                if let Some(c) = current.as_mut() {
                    c.output = Some(id);
                    c.last = LastMark::CommandExecuted;
                }
            }
            // The `D` of a row that does **not** carry an `A`: it belongs to
            // the command that was running.
            if let Some(code) = marks.exit {
                if !marks.prompt {
                    let text = self.pending_text(current.as_ref());
                    apply_exit(&mut current, &mut done, code, text);
                }
            }
        }
        if let Some(finished) = current.take() {
            let text = self.pending_text(Some(&finished));
            done.push(finished.into_command(text));
        }
        done.reverse();
        done
    }

    /// The rows that carry the `prompt` mark, **oldest first**.
    ///
    /// ## What it is for
    ///
    /// The window's **prompt jumps** move the view from one prompt to the
    /// next, and they need the **rows** the prompts are on — not the commands
    /// and not their text.
    ///
    /// ## Why this is not [`Grid::commands`]
    ///
    /// Because `commands()` reads the **text** of every command as well, and
    /// the text is the expensive half: a jump does not need it, and a person
    /// who presses `Alt+Up` a few times should not pay for the text of every
    /// command in the history each time.
    ///
    /// ## Why the ids and not the indexes
    ///
    /// For the reason the selection's `Point` names its lines by the id and
    /// not by an index: an index slides when the history is trimmed, and a
    /// jump that pointed at **other text** would be the worst kind of bug —
    /// it looks right until the moment it moves.
    pub fn prompt_lines(&self) -> Vec<LineId> {
        let history = self.scrollback_len();
        let total = history + self.lines().len();
        let mut out: Vec<LineId> = Vec::new();
        if total > 0 {
            self.for_each_row_rev(0, total - 1, |index, line| {
                if line.marks().prompt {
                    out.push(LineId(self.scrollback.dropped() + index as u64));
                }
            });
        }
        // The walk hands the rows over **newest first**, and the prompts are
        // wanted **oldest first** — the order a jump walks them in.
        out.reverse();
        out
    }

    /// The text of the command that is being described.
    ///
    /// It is the screen's content from the `B` to the end of that row's
    /// logical line — and it is empty when no `B` has been seen, because
    /// there is no command then.
    fn pending_text(&self, current: Option<&PendingCommand>) -> String {
        match current {
            Some(c) if c.last != LastMark::None => self.text_from(c.base, c.offset),
            _ => String::new(),
        }
    }

    /// The line at `index`, counting from the oldest line there is.
    ///
    /// The history's rows come first and the screen's after them, the same
    /// order [`Grid::line_id_of`] numbers them in.
    fn line_at_index(&self, index: usize) -> Option<std::borrow::Cow<'_, Line>> {
        let history = self.scrollback_len();
        if index < history {
            self.scrollback.get(index)
        } else {
            self.lines()
                .get(index - history)
                .map(std::borrow::Cow::Borrowed)
        }
    }

    /// The screen's content from `offset` in the row at `base` to the end of
    /// that row's logical line, without the trailing whitespace.
    ///
    /// This is the command's **text**: the protocol says that *"all text
    /// between FTCS_COMMAND_START and FTCS_COMMAND_EXECUTED … excluding
    /// terminal whitespace is considered the command the user entered"*, and
    /// the screen is where that text is — the user edits it while typing it,
    /// so the screen is the only place it is true.
    fn text_from(&self, base: usize, offset: u16) -> String {
        let mut rows: Vec<std::borrow::Cow<'_, Line>> = Vec::new();
        let mut index = base;
        while let Some(line) = self.line_at_index(index) {
            let wrapped = line.is_wrapped();
            rows.push(line);
            if !wrapped {
                break;
            }
            index += 1;
        }
        let mut out = String::new();
        let mut skip = offset;
        for (n, line) in rows.iter().enumerate() {
            // The last row of the group ends the logical line: the cells
            // after its last character are the padding the width made, and
            // they are not text.
            let upto = if n + 1 == rows.len() {
                line.content_len()
            } else {
                line.cells().len()
            };
            for col in 0..upto {
                if skip > 0 {
                    skip -= 1;
                    continue;
                }
                if line.cell(col as u16).is_continuation() {
                    continue;
                }
                line.push_text_of(col as u16, &mut out);
            }
        }
        out.trim_end().to_string()
    }

    // ------------------------------------------------------------ writing ----

    pub fn set_modes(&mut self, m: Modes) {
        self.modes = m;
    }

    pub fn modes_mut(&mut self) -> &mut Modes {
        &mut self.modes
    }

    /// `RIS` (`ESC c`) — a completely initial state, without allocating a new
    /// grid.
    pub fn reset(&mut self) {
        let cols = self.cols;
        let rows = self.rows;
        self.primary = vec![Line::blank(cols as usize); rows as usize];
        self.alt = vec![Line::blank(cols as usize); rows as usize];
        self.scrollback.clear();
        self.image_epoch += 1;
        self.top = 0;
        self.bottom = rows as usize - 1;
        self.cursor = Cursor::default();
        self.saved = None;
        self.saved_hidden = None;
        self.shell_cols_behind = None;
        self.modes = Modes::default();
        self.style = Style::default();
        self.pending_wrap = false;
        self.last_printed = ' ';
        self.title.clear();
        // A **new program** has no links: the table and the link that is open
        // are the old program's. The working directory is left alone — it
        // describes the session, not the program, and a `RIS` is rare enough
        // that losing the path would be a surprise.
        self.links = crate::hyperlink::HyperlinkTable::new(self.links.max());
        self.current_link = None;
        self.reset_tabs();
        self.mark_full();
    }

    fn reset_tabs(&mut self) {
        self.tab_stops = default_tab_stops(self.cols as usize);
    }

    /// The current graphic style.
    pub fn style(&self) -> (CellAttrs, Color, Color, Color) {
        (
            self.style.attrs,
            self.style.fg,
            self.style.bg,
            self.style.ul,
        )
    }

    pub fn set_style(&mut self, attrs: CellAttrs, fg: Color, bg: Color, ul: Color) {
        self.style = Style { attrs, fg, bg, ul };
    }

    // -------------------------------------------------------------- damage ----

    /// Hands the damage to the renderer and resets it to `None`.
    ///
    /// This — not `Snapshot::of` — is where the frame is consumed.
    /// `Snapshot::of` takes `&Grid` and only reads, so it *cannot* reset
    /// anything, and a region that vanished while the screen was being read
    /// could never be drawn; the renderer therefore does
    /// `let damage = grid.take_damage();` after it has the `Snapshot`.
    pub fn take_damage(&mut self) -> DamageRegion {
        std::mem::take(&mut self.damage)
    }

    /// The whole screen changed.
    pub(crate) fn mark_full(&mut self) {
        self.damage = DamageRegion::Full;
    }

    /// The cells `[x0,x1)` of the rows `[y0,y1)` changed, clipped to the grid.
    ///
    /// The clipping is why the `Rect` that reaches `DamageRegion::merge` is
    /// always inside the window, which is the precondition of the "a rectangle
    /// on a spanned row is covered by the span" rule in `damage.rs`.
    fn mark_rect(&mut self, x0: u16, y0: u16, x1: u16, y1: u16) {
        let r = Rect::new(
            x0.min(self.cols),
            y0.min(self.rows),
            x1.min(self.cols),
            y1.min(self.rows),
        );
        if r.is_empty() {
            return;
        }
        self.damage.merge(&DamageRegion::Rect(r));
    }

    /// The cells `[from,to)` of one row changed.
    fn mark_row(&mut self, row: u16, from: u16, to: u16) {
        self.mark_rect(from, row, to, row.saturating_add(1));
    }

    /// The whole rows `from..to` changed — a scroll, `IL` or `DL`.
    ///
    /// Whole rows and not a rectangle on purpose.
    fn mark_rows(&mut self, from: usize, to: usize) {
        let from = from.min(self.rows as usize);
        let to = to.min(self.rows as usize);
        if to <= from {
            return;
        }
        self.damage.merge(&DamageRegion::Lines { from, to });
    }

    // ------------------------------------------------------------- cursor ----

    /// Sets the cursor to the 0-based `(row, col)`, clamped to the grid.
    ///
    /// The clamping is deliberate: `CSI 99;99H` on a 3×2 grid must not leave the
    /// cursor outside it, because the next `print` would panic on the index.
    pub fn move_to(&mut self, row: u16, col: u16) {
        let (t, b) = (self.top as u16, self.bottom as u16);
        let (r, c) = if self.modes.origin {
            (t.saturating_add(row), col)
        } else {
            (row, col)
        };
        let max_r = if self.modes.origin { b } else { self.rows - 1 };
        self.cursor.row = r.min(max_r);
        self.cursor.col = c.min(self.cols - 1);
        self.pending_wrap = false;
    }

    /// A relative move; `dcol < 0` for `CUB`.
    pub fn move_relative(&mut self, drow: i32, dcol: i32) {
        let (lo, hi) = if self.modes.origin {
            (self.top as i32, self.bottom as i32)
        } else {
            (0, self.rows as i32 - 1)
        };
        let r = (self.cursor.row as i32 + drow).clamp(lo, hi);
        self.cursor.row = r as u16;
        let c = (self.cursor.col as i32 + dcol).clamp(0, self.cols as i32 - 1);
        self.cursor.col = c as u16;
        self.pending_wrap = false;
    }

    /// `CNL` / `CPL` — moving by rows with a column reset.
    pub fn move_line(&mut self, drow: i32, to_start: bool) {
        if to_start {
            self.cursor.col = 0;
        }
        self.move_relative(drow, 0);
    }

    /// `DECSC` / `CSI s`.
    pub fn save_cursor(&mut self) {
        self.saved = Some(Saved {
            cursor: self.cursor,
            style: self.style,
            origin: self.modes.origin,
            pending_wrap: self.pending_wrap,
        });
    }

    /// `DECRC` / `CSI u`. The saved cursor stays saved; with none, the cursor
    /// goes home with the default style.
    pub fn restore_cursor(&mut self) {
        let s = self.saved.unwrap_or(Saved {
            cursor: Cursor::default(),
            style: Style::default(),
            origin: false,
            pending_wrap: false,
        });
        self.cursor = s.cursor;
        self.style = s.style;
        self.modes.origin = s.origin;
        self.pending_wrap = s.pending_wrap;
        self.clamp_cursor();
    }

    fn clamp_cursor(&mut self) {
        self.cursor.row = self.cursor.row.min(self.rows - 1);
        self.cursor.col = self.cursor.col.min(self.cols - 1);
    }

    // ----------------------------------------------------------- scrolling ----

    /// `DECSTBM`. The arguments are 1-based and inclusive; `None` means the
    /// default (`\x1b[r` = the whole screen).
    pub fn set_scroll_region(&mut self, top: Option<u16>, bottom: Option<u16>) {
        let t = top.unwrap_or(1).max(1) as usize - 1;
        // `0` is the default bottom, symmetric with `param_or` in the private branch.
        let b = bottom.filter(|v| *v != 0).unwrap_or(self.rows) as usize - 1;
        let max = self.rows as usize - 1;
        let (t, b) = (t.min(max), b.min(max));
        // An invalid region (`CSI 5;2r`) is ignored, it does not leave an empty
        // one behind.
        if t >= b {
            self.top = 0;
            self.bottom = max;
        } else {
            self.top = t;
            self.bottom = b;
        }
        self.move_to(0, 0);
    }

    /// Puts a line into the history.
    ///
    /// The **limit** is the scrollback's own business now: the history knows
    /// how many lines it keeps, how many of them stay plain and where the old
    /// ones go, and the grid only hands it the line.
    fn push_scrollback(&mut self, line: Line) {
        self.scrolled_total += 1;
        self.scrollback.push(line);
        self.anchor_to_content();
    }

    /// What one line arriving does to the viewport.
    ///
    /// ## The whole rule, in one place
    ///
    /// `viewport_top` counts from the **bottom**, so a line pushed into the history moves every
    /// line the view is showing one row **up** unless the count moves with it. `Hold` moves it:
    /// one line in, one line of offset, and the same text stays on screen. `Follow` zeroes both
    /// the offset and the unseen count, which is the behaviour every terminal had until this
    /// task.
    ///
    /// **At the bottom neither mode does anything**, and that is not an accident: the person at
    /// the live edge is waiting for the prompt, and a prompt that arrives off-screen is a
    /// terminal that looks frozen.
    ///
    /// ## Why the clamp is here and not at the top
    ///
    /// Because the trim above may have removed the oldest line. A view anchored to the very
    /// oldest line has to move down by one to stay inside a history that just lost a line, and
    /// `clamp_viewport` is what makes that the same rule as every other push.
    fn anchor_to_content(&mut self) {
        if self.viewport_top > 0 {
            match self.output_scroll {
                OutputScroll::Follow => {
                    self.viewport_top = 0;
                    self.unseen = 0;
                }
                OutputScroll::Hold => {
                    self.viewport_top += 1;
                    self.unseen += 1;
                }
            }
        }
        self.clamp_viewport();
    }

    /// `LF` / `VT` / `FF` / `IND`: a row down, at the bottom of the region —
    /// scroll.
    pub fn index(&mut self) {
        self.pending_wrap = false;
        if self.cursor.row as usize == self.bottom {
            self.scroll_up(1);
        } else if (self.cursor.row as usize + 1) < self.rows as usize {
            self.cursor.row += 1;
        }
    }

    /// `RI` (`ESC M`): a row up, at the top of the region — scroll down.
    pub fn reverse_index(&mut self) {
        self.pending_wrap = false;
        if self.cursor.row as usize == self.top {
            self.scroll_down(1);
        } else if self.cursor.row > 0 {
            self.cursor.row -= 1;
        }
    }

    /// `SU` (`CSI n S`): raises the content of the region.
    ///
    /// The empty rows are inserted at `bottom`, not at the end of the vector:
    /// the region does not have to be the whole screen (`DECSTBM`), and the rows
    /// below it stay where they are.
    pub fn scroll_up(&mut self, n: usize) {
        let (t, b) = (self.top, self.bottom);
        let region_height = b - t + 1;
        let n = n.min(region_height);
        if n > 0 {
            self.mark_rows(t, b + 1);
        }
        let to_scrollback = !self.modes.alt_screen && t == 0;
        let cols = self.cols as usize;
        let mut dropped: Vec<Line> = Vec::with_capacity(n);
        {
            let lines = self.lines_mut();
            for _ in 0..n {
                dropped.push(lines.remove(t));
            }
            // The empty rows go to the **end of the region**. After removing `n`
            // rows from the top, the region holds `region_height - n` rows at
            // indices `t ..= t + region_height - n - 1`, so the first empty row
            // lands exactly there.
            //
            // With `b - n + k` (which is "the first empty at the place of the
            // last region row") a surviving row ended up at the **bottom of the
            // screen** instead of the top: `CSI 2 S` on a screen of `a`, `b`,
            // `c` gave `c` in the third row and two empties above, instead of
            // `c` in the first — a scroll in the wrong direction.
            for k in 0..n {
                lines.insert(t + (region_height - n) + k, Line::blank(cols));
            }
        }
        if to_scrollback {
            for l in dropped {
                self.push_scrollback(l);
            }
        }
    }

    /// `SD` (`CSI n T`): lowers the content of the region.
    ///
    /// The **mirror** of [`Grid::scroll_up`]: the region's **last** `n` rows go
    /// and `n` blank rows arrive at the **top** of the region, so the content
    /// moves **down** and the rows **below** the region do not move.
    ///
    /// ## Why the order is the fix
    ///
    /// An earlier version removed at `b` `n` times and inserted at `t`. That
    /// removes the region's last row `n` times over — the vector shrinks after
    /// the first removal, so the second one asks for an index the vector no
    /// longer has. On a 120×40 grid in the alternate screen the vector holds
    /// exactly 40 rows and the region ends at row 39, so the second removal
    /// panicked with
    ///
    /// ```text
    /// removal index (is 39) should be < len (is 39)
    /// ```
    ///
    /// and `htop`'s **first frame** killed the session: the panic is in the
    /// grid, so everything the program had drawn was lost and the screen was
    /// left in whatever state the panic found it. The real capture of
    /// `htop 3.4.1` panicked the same way, one region lower
    /// (`removal index (is 38) should be < len (is 38)`), because `htop` sets
    /// `ESC[29;39r` before it scrolls.
    ///
    /// The fix is **not** a clamp: clamping the index would drop rows
    /// silently, and a full-screen TUI would still come out wrong. The
    /// region's last `n` rows are removed — the same index `n` times, which
    /// takes exactly `b - n + 1 ..= b` because each removal shifts the next
    /// one into its place — and the blanks are inserted at the **top** of the
    /// region, which moves the content down.
    pub fn scroll_down(&mut self, n: usize) {
        let (t, b) = (self.top, self.bottom);
        let region_height = b - t + 1;
        let n = n.min(region_height);
        if n == 0 {
            return;
        }
        self.mark_rows(t, b + 1);
        let cols = self.cols as usize;
        let lines = self.lines_mut();
        // The region's **last** `n` rows: `b - n + 1 ..= b`.
        let last = b - n + 1;
        for _ in 0..n {
            lines.remove(last);
        }
        // The blank rows go to the **top** of the region, so the content moves
        // down — the other way round from `scroll_up`, which puts its blanks
        // at the bottom of the region.
        for k in 0..n {
            lines.insert(t + k, Line::blank(cols));
        }
    }

    fn wrap_line(&mut self) {
        // The row keeps its own text but changes how it is *joined* to the next
        // one, and that changes the pixels of the whole row — so it is damaged
        // even though not one of its cells was written.
        self.mark_row(self.cursor.row, 0, self.cols);
        let row = self.cursor.row as usize;
        if let Some(l) = self.lines_mut().get_mut(row) {
            l.wrapped = true;
        }
        self.cursor.col = 0;
        self.index();
    }

    // ---------------------------------------------------------- tab stops ----

    /// `HT`: the next tab stop to the right.
    pub fn tab(&mut self, n: usize) {
        let cols = self.cols as usize;
        for _ in 0..n.max(1) {
            let mut c = self.cursor.col as usize + 1;
            while c < cols && !self.tab_stops[c] {
                c += 1;
            }
            self.cursor.col = c.min(cols - 1) as u16;
        }
        self.pending_wrap = false;
    }

    /// `CBT` (`CSI n Z`): the tab stop to the left.
    pub fn back_tab(&mut self, n: usize) {
        for _ in 0..n.max(1) {
            let mut c = self.cursor.col as usize;
            while c > 0 && !self.tab_stops[c - 1] {
                c -= 1;
            }
            self.cursor.col = c as u16;
        }
        self.pending_wrap = false;
    }

    /// `HTS` (`ESC H`): a tab stop at the current column.
    pub fn set_tab_stop(&mut self) {
        if let Some(s) = self.tab_stops.get_mut(self.cursor.col as usize) {
            *s = true;
        }
    }

    /// `TBC` (`CSI n g`).
    pub fn clear_tab_stop(&mut self, all: bool) {
        if all {
            self.tab_stops.iter_mut().for_each(|s| *s = false);
        } else if let Some(s) = self.tab_stops.get_mut(self.cursor.col as usize) {
            *s = false;
        }
    }

    // ------------------------------------------------------------ printing ----

    /// Writes one character at the current position.
    ///
    /// `vte` calls this per `char`, not per byte — `vte::Parser` keeps the
    /// partial UTF-8 itself (`partial_utf8` in its source), so there is no need
    /// for our version and none should exist. `tests/chunking.rs` checks that
    /// this is true at all `len - 1` cut positions.
    pub fn print(&mut self, c: char) {
        if c.is_control() {
            return;
        }
        // **Output brings the viewport home — in `Follow` only**. This line used to be
        // unconditional, which is exactly why reading `tail -f` meant the text moved up by one
        // row per line of output: `push_scrollback` counts `viewport_top` from the bottom, so a
        // character arriving did not move the offset and everything the person was reading slid
        // off the top of the screen.
        //
        // `Follow` still exists and still does this, because a person who wants the prompt back
        // at any cost has to be able to ask for it — and because at the bottom it is what makes
        // the prompt arrive at all.
        //
        // On `print` and not on `feed`, because `feed` is how bytes **arrive** and a parser
        // must be able to write without the viewport moving — a full-screen program's redraw
        // would otherwise yank a scrolled-back reader to the bottom on every frame. The line the
        // text stays on is settled by `push_scrollback`, the only place that knows a line has
        // really left the screen.
        if self.output_scroll == OutputScroll::Follow {
            self.viewport_top = 0;
            self.unseen = 0;
        }
        let w = match UnicodeWidthChar::width(c) {
            Some(0) | None => {
                self.zero_width(c);
                return;
            }
            Some(w) => w.min(2) as u16,
        };

        // ZWJ: if the base cell is waiting for a continuation, we join into it
        // and do **not** move the cursor. A character-by-character width
        // computation would give 6 instead of 2.
        if let Some(base) = self.zwj_target() {
            self.append_to_cluster(base, c);
            let row = self.cursor.row as usize;
            if let Some(l) = self.lines_mut().get_mut(row) {
                l.cell_mut(base).set_zwj_pending(false);
            }
            return;
        }

        if self.pending_wrap {
            self.pending_wrap = false;
            self.wrap_line();
        }

        if self.cursor.col + w > self.cols {
            if self.cursor.col + 1 == self.cols {
                // Only the last column. The wrap is deferred.
                let col = self.cols - 1;
                self.write_cell(c, w, col);
                self.pending_wrap = self.modes.autowrap;
                self.last_printed = c;
                return;
            }
            if self.modes.autowrap {
                self.wrap_line();
            } else {
                self.cursor.col = self.cols - w;
            }
        }

        if self.modes.insert {
            self.insert_blanks(w as usize);
        }

        let col = self.cursor.col;
        self.write_cell(c, w, col);
        let mut next = col + w;
        if next >= self.cols {
            next = self.cols - 1;
            self.pending_wrap = self.modes.autowrap;
        }
        self.cursor.col = next;
        self.last_printed = c;
    }

    /// Writes the last character repeated `n` times (`CSI n b`).
    pub fn repeat_last(&mut self, n: usize) {
        let c = self.last_printed;
        for _ in 0..n {
            self.print(c);
        }
    }

    /// Fixes the width marks before a write, so that no cell is left as a
    /// "continuation with no wide cell to its left", nor a wide cell with no
    /// continuation to its right.
    fn prepare_write(&mut self, col: u16, w: usize) -> (u16, u16) {
        // The span this call may change, `[from, to)`: the written cell(s) plus
        // whatever has to be repaired around it. It is **returned** instead of
        // recorded here because the line is borrowed mutably for the whole call
        // and the damage needs `&mut self`.
        let mut from = col;
        let mut to = col.saturating_add(w as u16);
        let cols = self.cols;
        let row = self.cursor.row as usize;
        let Some(line) = self.lines_mut().get_mut(row) else {
            return (from, to);
        };
        line.pad_to(usize::from(cols).max(col as usize + w));
        // We write **over a wide cell** → its continuation is left without a
        // pair. Without this, a row that had `日` in columns 0–1 and whose
        // column 0 is overwritten with `X` keeps a width-1 `X` and a width-0
        // continuation in column 1, and the renderer draws nothing there — a
        // "hole" in the middle of the row.
        if line.cell(col).is_wide() && (col as usize + 1) < line.cells.len() {
            let d = col + 1;
            line.clear_cluster(d);
            let cont = line.cell_mut(d);
            cont.set_ch(' ');
            cont.set_width(CellWidth::Normal);
            to = to.max(d.saturating_add(1));
        }
        // We write over a continuation → the cell to the left stops being wide.
        if line.cell(col).is_continuation() {
            if col > 0 {
                let left = line.cell_mut(col - 1);
                left.set_width(CellWidth::Normal);
                left.set_ch(' ');
                line.clear_cluster(col - 1);
                from = from.min(col - 1);
            } else {
                line.cell_mut(col).set_width(CellWidth::Normal);
            }
        }
        // A wide cell to the right loses its continuation → both go back to
        // normal.
        let right = col as usize + w;
        let right_is_continuation = right > 0
            && right < cols as usize
            && right < line.cells.len()
            && line.cell(right as u16).is_continuation();
        if right_is_continuation {
            let left = line.cell_mut((right - 1) as u16);
            left.set_width(CellWidth::Normal);
            left.set_ch(' ');
            line.clear_cluster((right - 1) as u16);
            let right_cell = line.cell_mut(right as u16);
            right_cell.set_width(CellWidth::Normal);
            right_cell.set_ch(' ');
            to = to.max((right as u16).saturating_add(1));
        }
        (from, to)
    }

    fn write_cell(&mut self, c: char, w: u16, col: u16) {
        // The written cells **and** the neighbours `prepare_write` had to repair:
        // a wide cell to the left of a continuation, a continuation to the
        // right of a wide cell. Both are cells whose pixels change.
        let (from, to) = self.prepare_write(col, w as usize);
        self.mark_row(self.cursor.row, from, to);
        let row = self.cursor.row as usize;
        let style = self.style;
        // The link the program is in, read **before** the row is borrowed: the
        // cell that is written now belongs to it, and a cell written after
        // `OSC 8 ; ; ST` belongs to none.
        let link = self.current_link;
        let Some(lines) = self.lines_mut().get_mut(row) else {
            return;
        };
        if col as usize >= lines.cells.len() {
            lines.pad_to(col as usize + w as usize);
        }
        lines.clear_cluster(col);
        lines.clear_link(col);
        {
            let c0 = lines.cell_mut(col);
            c0.set_ch(c);
            c0.set_width(if w == 2 {
                CellWidth::Wide
            } else {
                CellWidth::Normal
            });
            c0.set_fg(style.fg);
            c0.set_bg(style.bg);
            c0.set_attrs(style.attrs);
        }
        if let Some(id) = link {
            lines.set_link(col, id);
        }
        if w == 2 && (col as usize + 1) < lines.cells.len() {
            lines.clear_cluster(col + 1);
            lines.clear_link(col + 1);
            let c1 = lines.cell_mut(col + 1);
            c1.set_ch(' ');
            c1.set_width(CellWidth::Continuation);
            c1.set_fg(style.fg);
            c1.set_bg(style.bg);
            c1.set_attrs(style.attrs);
            if let Some(id) = link {
                // The **second half** of a wide glyph is part of the link: a
                // person who points at the right half of a wide character is
                // pointing at the character.
                lines.set_link(col + 1, id);
            }
        }
    }

    /// The C0 controls (`Perform::execute`).
    ///
    /// `vte` forwards here also the C0 decoded out of UTF-8 (`0x80..=0x9F`), so
    /// `0x9B` (CSI) is not treated as a control but as a character that `print`
    /// ignores. `BS` in the first column does **not** move to the previous row:
    /// that is done only by `DECRLM` (`?45`), which this crate remembers but does
    /// not yet apply to `BS`.
    pub fn execute(&mut self, b: u8) {
        match b {
            0x07 => {} // BEL — an audible signal, does not touch the grid
            0x08 => {
                // BS erases the deferred wrap: otherwise the first character
                // after an `ESC[3G` at the end of a row would appear on the
                // next row.
                self.pending_wrap = false;
                if self.cursor.col > 0 {
                    self.cursor.col -= 1;
                }
            }
            0x09 => self.tab(1), // HT
            0x0a..=0x0c => {
                // LF, VT, FF. `LNM` (20) turns LF into CRLF.
                if self.modes.newline {
                    self.cursor.col = 0;
                }
                self.index();
            }
            0x0d => {
                self.cursor.col = 0;
                self.pending_wrap = false;
            }
            // ESC (0x1b) is already handled as `esc_dispatch`; everything else is
            // ignored.
            _ => {}
        }
    }

    /// A width-0 character: a combining mark, a ZWJ or a variation selector.
    fn zero_width(&mut self, c: char) {
        let Some(base) = self.base_col_left_of_cursor() else {
            // Otherwise the first character of a row would silently destroy the
            // content of the previous line.
            let col = self.cursor.col;
            self.write_cell(c, 1, col);
            if self.cursor.col + 1 >= self.cols {
                self.pending_wrap = self.modes.autowrap;
            } else {
                self.cursor.col += 1;
            }
            return;
        };

        if c == '\u{200D}' {
            // The ZWJ is appended to the cluster immediately and **marks** that
            // the next wide character goes into the same cell. Writing it
            // immediately (rather than at the join) means the order
            // `base, ZWJ, join` does not depend on whether the next character
            // arrives at all.
            let ok = self.append_to_cluster(base, c);
            let row = self.cursor.row as usize;
            if ok {
                if let Some(l) = self.lines_mut().get_mut(row) {
                    l.cell_mut(base).set_zwj_pending(true);
                }
            }
            return;
        }
        self.append_to_cluster(base, c);
    }

    /// The column of the base cell to the left of the cursor, skipping the
    /// continuations of wide characters.
    fn base_col_left_of_cursor(&self) -> Option<u16> {
        if self.cursor.col == 0 {
            return None;
        }
        let mut c = self.cursor.col - 1;
        let l = self.lines().get(self.cursor.row as usize)?;
        while (c as usize) < l.cells.len() && l.cell(c).is_continuation() {
            if c == 0 {
                return None;
            }
            c -= 1;
        }
        if (c as usize) < l.cells.len() {
            Some(c)
        } else {
            None
        }
    }

    fn zwj_target(&self) -> Option<u16> {
        let base = self.base_col_left_of_cursor()?;
        let l = self.lines().get(self.cursor.row as usize)?;
        if (base as usize) < l.cells.len() && l.cell(base).attrs().zwj_pending() {
            Some(base)
        } else {
            None
        }
    }

    /// Adds a character to the cluster of the base cell, respecting the anti-DoS
    /// limit.
    ///
    /// The limit is counted as the number of width-0 characters in the cluster.
    /// ZWJ is counted too, which is deliberately stricter: a two-ZWJ emoji family
    /// is below the limit with a large margin, while a malicious server cannot
    /// fill a cell with endless `U+0300`.
    fn append_to_cluster(&mut self, base: u16, c: char) -> bool {
        let row = self.cursor.row as usize;
        let Some(l) = self.lines_mut().get_mut(row) else {
            return false;
        };
        if base as usize >= l.cells.len() {
            return false;
        }
        let current = l.text_of(base);
        let zero_width_count = current
            .chars()
            .filter(|x| UnicodeWidthChar::width(*x) == Some(0))
            .count();
        if zero_width_count >= MAX_COMBINING_PER_CELL {
            return false;
        }
        let mut new_text = current;
        new_text.push(c);
        l.set_cluster(base, new_text);
        // The cluster is in the cell to the **left** of the cursor, not in the
        // cursor cell: without this the renderer would never learn that the
        // glyph changed shape (an `e` becomes an `é` in the same cell).
        self.mark_row(self.cursor.row, base, base.saturating_add(1));
        true
    }

    // ------------------------------------------------------------- erasing ----

    /// `EL` (`CSI n K`).
    pub fn erase_in_line(&mut self, mode: u16, selective: bool) {
        let cols = self.cols;
        let col = self.cursor.col;
        let (start, end) = match mode {
            0 => (col, cols),
            1 => (0, (col + 1).min(cols)),
            2 => (0, cols),
            _ => return,
        };
        self.erase_span(self.cursor.row, start, end, selective);
    }

    /// `ED` (`CSI n J`).
    pub fn erase_in_display(&mut self, mode: u16, selective: bool) {
        let (cols, rows) = (self.cols, self.rows);
        let (row, col) = (self.cursor.row, self.cursor.col);
        // A pictures-clearing erase: the whole screen (2), the history (3), or "to the end"
        // from home (what `clear` and some shells send as `ESC[H ESC[J`).
        if mode == 2 || mode == 3 || (mode == 0 && row == 0 && col == 0) {
            self.image_epoch += 1;
            // What is written next does not continue the history's last line.
            if !self.modes.alt_screen {
                self.scrollback.end_newest_line();
            }
        }
        match mode {
            0 => {
                self.erase_span(row, col, cols, selective);
                for r in row + 1..rows {
                    self.erase_span(r, 0, cols, selective);
                }
            }
            1 => {
                self.erase_span(row, 0, col + 1, selective);
                for r in 0..row {
                    self.erase_span(r, 0, cols, selective);
                }
            }
            2 => {
                for r in 0..rows {
                    self.erase_span(r, 0, cols, selective);
                }
            }
            // `CSI 3 J` clears the **scrollback**, not the screen.
            3 => {
                self.scrollback.clear();
            }
            _ => {}
        }
        self.pending_wrap = false;
    }

    /// `ECH` (`CSI n X`).
    pub fn erase_chars(&mut self, n: usize) {
        let end = (self.cursor.col as usize + n).min(self.cols as usize) as u16;
        self.erase_span(self.cursor.row, self.cursor.col, end, false);
    }

    fn erase_span(&mut self, row: u16, start: u16, end: u16, selective: bool) {
        let bg = self.style.bg;
        // The span that was **really** erased, so that a selective erase over
        // protected text (`SGR`-marked cells) does not report damage it did not
        // do. `None` until the first cell is written to.
        let mut erased_from: Option<u16> = None;
        let mut erased_to: usize = 0;
        {
            let cols = usize::from(self.cols);
            let Some(l) = self.lines_mut().get_mut(row as usize) else {
                return;
            };
            l.pad_to(cols);
            let upper = (start as usize).min(l.cells.len());
            let lower = (end as usize).min(l.cells.len());
            for c in upper..lower {
                let c = c as u16;
                if selective && l.cell(c).attrs().protected() {
                    continue;
                }
                // A wide cell is erased **with** its continuation. Leaving a wide
                // cell turned into an ordinary one and the continuation in place
                // means "a continuation with no wide cell to its left" — a state the
                // renderer cannot repair, and which shows up in a golden image as a
                // half glyph.
                let was_wide = l.cell(c).is_wide();
                l.erase_cell(c, bg);
                let mut span_end = c as usize + 1;
                if was_wide && (c as usize + 1) < l.cells.len() {
                    let d = c + 1;
                    // The continuation keeps its **colours** — it is a cell of
                    // the row and the row's background is what is drawn there —
                    // but its cluster and its link go with the wide cell it
                    // belonged to.
                    l.clear_cluster(d);
                    l.clear_link(d);
                    let cell = l.cell_mut(d);
                    cell.set_ch(' ');
                    cell.set_width(CellWidth::Normal);
                    // The continuation cell to the right is erased too, so the
                    // damaged span reaches one cell further than the span that
                    // was asked for.
                    span_end += 1;
                }
                erased_from.get_or_insert(c);
                erased_to = erased_to.max(span_end);
            }
        }
        if let Some(from) = erased_from {
            let to = erased_to.min(self.cols as usize) as u16;
            self.mark_row(row, from, to);
        }
    }

    // ------------------------------------------------- inserting / deleting ----

    /// `ICH` (`CSI n @`): inserts `n` empty cells at the cursor column.
    ///
    /// The cell that falls off the right is **discarded**, not written back at
    /// the end of the row: `abcde` + ICH 2 at column 1 gives `a  bc`, not
    /// `a  bcde`.
    pub fn insert_chars(&mut self, n: usize) {
        let cols = self.cols as usize;
        let col = (self.cursor.col as usize).min(cols);
        let row = self.cursor.row;
        if n > 0 {
            self.mark_row(row, col as u16, self.cols);
        }
        let bg = self.style.bg;
        if let Some(l) = self.lines_mut().get_mut(row as usize) {
            l.pad_to(cols);
            let actual = n.min(cols - col).min(l.cells.len().saturating_sub(col));
            let length_before = l.cells.len();
            for k in 0..actual {
                l.cells.insert(col + k, Cell::blank(bg));
            }
            l.cells.truncate(length_before);
        }
        self.move_clusters(row, col, n, true);
        self.fix_continuations(row);
    }

    /// `DCH` (`CSI n P`): deletes `n` cells and pulls the rest to the left.
    pub fn delete_chars(&mut self, n: usize) {
        let col = (self.cursor.col as usize).min(self.cols as usize);
        let row = self.cursor.row;
        if n > 0 {
            self.mark_row(row, col as u16, self.cols);
        }
        let bg = self.style.bg;
        let cols = usize::from(self.cols);
        if let Some(l) = self.lines_mut().get_mut(row as usize) {
            l.pad_to(cols);
            let actual = n.min(l.cells.len().saturating_sub(col));
            let length_before = l.cells.len();
            l.cells.drain(col..col + actual);
            for _ in 0..actual {
                l.cells.insert(l.cells.len(), Cell::blank(bg));
            }
            l.cells.truncate(length_before);
        }
        self.move_clusters(row, col, n, false);
        self.fix_continuations(row);
    }

    /// Moves the combining characters (and their `extra` indices) after cells
    /// have been moved.
    ///
    /// `LineExtra` is indexed **by column**, not by position in the array, so on
    /// an insert or delete every index has to be relocated. Without this a
    /// combining character stays at a number that now points at a different cell
    /// — and `é` silently turns into `ĝ`. So the cluster list is read **before**
    /// the move and written again onto the new columns.
    fn move_clusters(&mut self, row: u16, at: usize, n: usize, inserting: bool) {
        let Some(l) = self.lines_mut().get_mut(row as usize) else {
            return;
        };
        let mut moved: Vec<(usize, Box<str>)> = Vec::new();
        for (col, cell) in l.cells.iter().enumerate() {
            let cluster = cell
                .extra()
                .and_then(|i| l.extras.get(i as usize))
                .and_then(|e| e.cluster.clone());
            let Some(t) = cluster else {
                continue;
            };
            let target = if inserting {
                if col >= at {
                    col + n
                } else {
                    col
                }
            } else if col >= at + n {
                col - n
            } else if col >= at {
                continue; // the cell is deleted, the cluster disappears with it
            } else {
                col
            };
            if target < l.cells.len() {
                moved.push((target, t));
            }
        }
        l.extras.clear();
        for c in l.cells.iter_mut() {
            c.set_extra(None);
        }
        for (col, t) in moved {
            l.set_cluster(col as u16, t.to_string());
        }
    }

    /// Returns a cell marked as a continuation to the ordinary state when its
    /// wide cell no longer exists to its left.
    ///
    /// It is called after content moves right/left (`ICH`/`DCH`), because the
    /// rotation can separate a continuation from its cell. It is not in the
    /// writing loop: `print` already fixes its two cells before writing, and this
    /// pass is `O(width)` and therefore belongs only where content really
    /// travels.
    fn fix_continuations(&mut self, row: u16) {
        let Some(l) = self.lines_mut().get_mut(row as usize) else {
            return;
        };
        for c in 0..l.cells.len() {
            if !l.cells[c].is_continuation() {
                continue;
            }
            if c == 0 || !l.cells[c - 1].is_wide() {
                l.cells[c].set_width(CellWidth::Normal);
                l.cells[c].set_ch(' ');
            }
        }
    }

    fn insert_blanks(&mut self, n: usize) {
        let bg = self.style.bg;
        let row = self.cursor.row;
        self.insert_chars(n);
        // `IRM` inserts empty cells with the **current** style, not the default
        // one.
        let fg = self.style.fg;
        let attrs = self.style.attrs;
        let start = self.cursor.col as usize;
        let Some(l) = self.lines_mut().get_mut(row as usize) else {
            return;
        };
        let end = (start + n).min(l.cells.len());
        for c in start..end {
            let cell = l.cell_mut(c as u16);
            if cell.is_blank() {
                cell.set_fg(fg);
                cell.set_attrs(attrs);
                cell.set_bg(bg);
            }
        }
    }

    /// `IL` (`CSI n L`): inserts rows **at the current position**, up to the end
    /// of the region.
    pub fn insert_lines(&mut self, n: usize) {
        let (t, b) = (self.top, self.bottom);
        let row = self.cursor.row as usize;
        if row < t || row > b {
            return;
        }
        let cols = self.cols as usize;
        let n = n.min(b - row + 1);
        if n > 0 {
            self.mark_rows(row, b + 1);
        }
        let lines = self.lines_mut();
        for _ in 0..n {
            lines.remove(b);
            lines.insert(row, Line::blank(cols));
        }
    }

    /// `DL` (`CSI n M`).
    pub fn delete_lines(&mut self, n: usize) {
        let (t, b) = (self.top, self.bottom);
        let row = self.cursor.row as usize;
        if row < t || row > b {
            return;
        }
        let cols = self.cols as usize;
        let n = n.min(b - row + 1);
        if n > 0 {
            self.mark_rows(row, b + 1);
        }
        let lines = self.lines_mut();
        for _ in 0..n {
            lines.remove(row);
            lines.insert(b, Line::blank(cols));
        }
    }

    // ------------------------------------------------------------ alternate ----

    /// Toggles the alternate screen (`?47`, `?1047`, `?1049`).
    pub fn set_alt_screen(&mut self, on: bool, clear_on_enter: bool, clear_on_exit: bool) {
        if on == self.modes.alt_screen {
            return;
        }
        let cols = self.cols as usize;
        let rows = self.rows as usize;
        if on {
            if clear_on_enter {
                self.alt = vec![Line::blank(cols); rows];
            }
            self.top = 0;
            self.bottom = rows - 1;
        } else {
            // Before the switch: the live cursor still belongs to the
            // full-screen program.
            if let Some(laid_at) = self.shell_cols_behind.take() {
                let now = std::mem::replace(&mut self.cols, laid_at);
                self.resize_shell_screen(cols, rows, &mut ReflowReport::default());
                self.cols = now;
            }
            if clear_on_exit {
                self.alt = vec![Line::blank(cols); rows];
            }
            self.top = 0;
            self.bottom = rows - 1;
        }
        self.modes.alt_screen = on;
        std::mem::swap(&mut self.saved, &mut self.saved_hidden);
        self.image_epoch += 1;
        // The two screens' rows take the **same** ids, so a selection taken
        // on one of them would point at the other one's text: the epoch says
        // that the rows are not the rows they were.
        self.scrollback.bump_epoch();
        // The rows are not the rows they were, so the place the search for
        // the **oldest** marked line starts at is not the place it was.
        self.marked_cursor = None;
        // The renderer is now looking at another buffer: not one pixel of it
        // survives, so there is no smaller region that would be true.
        self.mark_full();
    }

    // -------------------------------------------------------------- reflow ----

    /// Changes the window dimensions and returns what it did.
    ///
    /// The caller decides whether it will interrupt after some time — this crate
    /// does not know what "8 ms" means and deliberately does not implement
    /// interruption: it has to be usable from the command line too, without a
    /// task and without an async runtime.
    pub fn resize(&mut self, cols: u16, rows: u16) -> ReflowReport {
        let cols = cols.max(1);
        let rows = rows.max(1);
        let mut report = ReflowReport::default();
        let changed = cols != self.cols || rows != self.rows;

        if changed {
            if self.host_repaints && self.modes.alt_screen {
                // The host re-lays it once, when the full-screen program ends.
                self.shell_cols_behind.get_or_insert(self.cols);
            } else {
                self.resize_shell_screen(usize::from(cols), usize::from(rows), &mut report);
            }
        }

        if cols != self.cols {
            // The rows are re-laid, so the ids of the rows after the re-laid
            // ones move: the epoch says so, and anything taken under the
            // old epoch is dropped rather than applied to other text.
            self.scrollback.bump_epoch();
            // The rows are re-laid, so the ids move: the place the search for
            // the **oldest** marked line starts at is not the place it was.
            self.marked_cursor = None;
            self.cols = cols;
            for l in self.alt.iter_mut() {
                // The alternate screen is cut, never re-laid and never pushed
                // into the history; `cut_to` repairs a wide cell whose
                // continuation would fall past the new right edge (CODE-B-13).
                l.cut_to(cols as usize);
                l.pad_to(cols as usize);
            }
            self.reset_tabs();
        }

        if rows != self.rows {
            let new = rows as usize;
            self.alt
                .resize_with(new, || Line::blank(self.cols as usize));
            if self.modes.alt_screen {
                // The alternate rows are numbered after the history, which
                // may have grown: their ids now name other rows.
                self.scrollback.bump_epoch();
            }
            self.rows = rows;
            self.top = 0;
            self.bottom = new - 1;
        }

        self.clamp_cursor();
        if changed {
            // Reflow re-lays every row, appends or drops rows and shifts the
            // cursor; there is no smaller region that stays true.
            self.mark_full();
        }
        // A width change can **shorten** the history under a fixed offset — it
        // takes lines back onto the screen — and a height change pushes
        // lines in, which `push_scrollback` has already anchored. Either way the
        // offset has to be inside the history that exists, or the view draws blank
        // rows for a history it still has.
        self.clamp_viewport();
        report
    }

    /// Whether a width change re-lays the rows or truncates them.
    ///
    /// The schema's `terminal.reflow`. `false` is the "dumb pipe" behaviour:
    /// the rows are cut at the new width and the text that does not fit is
    /// gone.
    pub fn set_reflow_enabled(&mut self, enabled: bool) {
        self.reflow_enabled = enabled;
    }

    /// Whether a width change re-lays the rows or truncates them.
    pub fn reflow_enabled(&self) -> bool {
        self.reflow_enabled
    }

    /// Says that the host draws the screen again after a resize, from a buffer
    /// that holds only the screen. The Windows console does.
    ///
    /// A resize then never moves a row from the history to the screen: the
    /// repaint would write over it.
    pub fn set_host_repaints(&mut self, repaints: bool) {
        self.host_repaints = repaints;
    }

    /// Whether the host draws the screen again after a resize.
    pub fn host_repaints(&self) -> bool {
        self.host_repaints
    }

    /// Re-lays the **history** at `width`, in pieces that fit in
    /// `budget_ms`.
    ///
    /// The screen is re-laid at once when the window is resized; the history
    /// is a million lines and cannot be. So the history is re-laid here, in
    /// pieces, and the window calls this **once per frame** — the call does
    /// as much as the budget allows and leaves the rest for the next frame.
    ///
    /// The re-lay is **resumable**: it is over when this returns `done`, and
    /// a call that runs out of budget leaves the rest for the next one. And
    /// the history's **text is correct at every step** — the rows that have
    /// been re-laid are at the new width and the rows that have not are at
    /// the old one, and both hold the same text.
    ///
    /// A history that is **already** at this width is not re-laid again: the
    /// width is the cache's key, and a window that is being dragged calls
    /// this on every frame with the same width.
    pub fn relay_scrollback(
        &mut self,
        width: u16,
        budget_ms: u64,
    ) -> crate::scrollback::ReflowProgress {
        // The history's rows are re-laid, so their ids move: the place the
        // search for the **oldest** marked line starts at is not the place it
        // was.
        self.marked_cursor = None;
        let before = self.scrollback_len();
        let progress = self
            .scrollback
            .relay(width, std::time::Duration::from_millis(budget_ms));
        if self.scrollback_len() != before {
            self.image_epoch += 1;
        }
        progress
    }

    /// How far the re-lay of the history has got.
    pub fn reflow_progress(&self) -> crate::scrollback::ReflowProgress {
        self.scrollback.relay_progress()
    }

    /// The saved cursor of the shell's (primary) screen.
    fn shell_saved_mut(&mut self) -> &mut Option<Saved> {
        if self.modes.alt_screen {
            &mut self.saved_hidden
        } else {
            &mut self.saved
        }
    }

    /// Puts a row that a resize took off the shell's screen into the history.
    fn keep_shell_row(&mut self, line: Line) {
        if self.modes.alt_screen {
            // `scrolled_total` anchors the pictures of the screen that is
            // shown, and no row of the alternate screen has moved.
            self.scrollback.push(line);
            self.anchor_to_content();
        } else {
            self.push_scrollback(line);
        }
    }

    /// Takes the newest row of the history back for the shell's screen.
    fn take_back_shell_row(&mut self) -> Option<Line> {
        let line = self.scrollback.pop_back()?;
        if !self.modes.alt_screen {
            self.scrolled_total = self.scrolled_total.saturating_sub(1);
        }
        self.viewport_top = self.viewport_top.saturating_sub(1);
        self.unseen = self.unseen.saturating_sub(1);
        Some(line)
    }

    /// The newest logical line of the history, oldest row first: its last row
    /// and every row that wraps into it.
    fn take_back_shell_line(&mut self) -> Vec<Line> {
        let mut rows = Vec::new();
        while let Some(row) = self.take_back_shell_row() {
            rows.push(row);
            if !self.scrollback.newest_wraps() {
                break;
            }
        }
        rows.reverse();
        rows
    }

    /// Fits the shell's screen to `cols` × `rows`, before `self.cols` and
    /// `self.rows` change.
    ///
    /// A new width re-lays the logical lines, including the one that began in
    /// the history. The blank rows below the cursor and the last text go
    /// first; the rows that still do not fit leave from the top. A wider screen
    /// takes back the rows a re-lay pushed out, as far as there is room. The
    /// cursors stay on their characters.
    ///
    /// On a host that repaints, only the screen's own rows are re-laid, as the
    /// host does, and nothing comes back from the history.
    fn resize_shell_screen(&mut self, cols: usize, rows: usize, report: &mut ReflowReport) {
        let alt = self.modes.alt_screen;
        let widening = cols > usize::from(self.cols);
        let rewrap = cols != usize::from(self.cols) && self.reflow_enabled;
        let anchor = |cursor: Cursor, pending: bool| Anchor {
            row: usize::from(cursor.row),
            col: usize::from(cursor.col),
            pending,
        };
        let live = (!alt).then(|| anchor(self.cursor, self.pending_wrap));
        let saved = self
            .shell_saved_mut()
            .map(|s| anchor(s.cursor, s.pending_wrap));
        let mut anchors = [live, saved];
        let mut screen = std::mem::take(&mut self.primary);
        let mut brought_back = 0;
        let mut moved = false;

        if rewrap {
            self.scrollback.set_read_width(cols as u16);
            if !self.host_repaints && self.scrollback.newest_wraps() {
                let mut head = self.take_back_shell_line();
                brought_back = head.len();
                head.append(&mut screen);
                screen = head;
                for a in anchors.iter_mut().flatten() {
                    a.row += brought_back;
                }
            }
            (screen, moved) = self.rewrap(screen, cols, brought_back, &mut anchors, report);
        } else if cols != usize::from(self.cols) {
            for row in screen.iter_mut() {
                row.cut_to(cols);
            }
        }

        let cursor_row = anchors[0].or(anchors[1]).map_or(0, |a| a.row);
        let last_shown = screen
            .iter()
            .rposition(|l| !l.is_empty_on_screen())
            .unwrap_or(0);
        screen.truncate(rows.max(cursor_row.max(last_shown) + 1).min(screen.len()));

        let over = screen.len().saturating_sub(rows);
        for mut line in screen.drain(..over) {
            line.from_reflow |= rewrap;
            self.keep_shell_row(line);
        }
        for a in anchors.iter_mut().flatten() {
            a.row = a.row.saturating_sub(over);
        }
        if rewrap {
            report.truncated_lines = over;
        }

        // Rows an earlier re-lay pushed out come back into the free room.
        let mut pulled = Vec::new();
        let mut free = rows - screen.len();
        while rewrap
            && widening
            && !self.host_repaints
            && free > 0
            && self.scrollback.newest_from_reflow()
        {
            let group = self.take_back_shell_line();
            let mut laid = relay_group(&group, cols, 0);
            let keep = laid.len().min(free);
            for mut line in laid.drain(..laid.len() - keep) {
                line.from_reflow = true;
                self.keep_shell_row(line);
            }
            free -= keep;
            pulled.push(laid);
        }
        let pulled: Vec<Line> = pulled.into_iter().rev().flatten().collect();
        if !pulled.is_empty() {
            moved = true;
            for a in anchors.iter_mut().flatten() {
                a.row += pulled.len();
            }
        }
        if rewrap && widening {
            report.restored_from_scrollback = brought_back + pulled.len();
        }

        let mut primary = pulled;
        primary.append(&mut screen);
        primary.resize_with(rows, || Line::blank(cols));
        self.primary = primary;

        let [live, saved] = anchors;
        if let Some(a) = live {
            self.cursor.row = a.row.min(rows - 1) as u16;
            self.cursor.col = a.col.min(cols - 1) as u16;
            self.pending_wrap = a.pending && a.col + 1 >= cols;
        }
        if let (Some(a), Some(s)) = (saved, self.shell_saved_mut()) {
            s.cursor.row = a.row.min(rows - 1) as u16;
            s.cursor.col = a.col.min(cols - 1) as u16;
            s.pending_wrap = a.pending && a.col + 1 >= cols;
        }
        if alt {
            self.cursor.row = self.cursor.row.min(rows as u16 - 1);
            self.cursor.col = self.cursor.col.min(cols as u16 - 1);
            self.pending_wrap &= usize::from(self.cursor.col) + 1 == cols;
        } else if moved {
            // Pictures are anchored by row: drop them rather than let one sit
            // beside other text.
            self.image_epoch += 1;
        }
    }

    /// Re-lays the logical lines of `old` at `cols` and moves the anchors with
    /// their characters. The flag says whether any line changed place.
    fn rewrap(
        &self,
        old: Vec<Line>,
        cols: usize,
        brought_back: usize,
        anchors: &mut [Option<Anchor>; 2],
        report: &mut ReflowReport,
    ) -> (Vec<Line>, bool) {
        let mut out: Vec<Line> = Vec::with_capacity(old.len());
        let mut moved = false;
        // An anchor is moved once: its new row can fall into a later group.
        let mut done = [false; 2];
        let mut i = 0;
        while i < old.len() {
            let mut len = 1;
            while old[i + len - 1].wrapped && i + len < old.len() {
                len += 1;
            }
            let group = &old[i..i + len];
            if len > 1 {
                report.merging_wrap_groups += 1;
            }
            // Where each anchor of this line is, in columns from its start.
            let mut offsets = [None; 2];
            for (n, a) in anchors.iter().enumerate() {
                let Some(a) = a.filter(|a| !done[n] && (i..i + len).contains(&a.row)) else {
                    continue;
                };
                let before: usize = old[i..a.row].iter().map(Line::full_width).sum();
                let cell = old[a.row].cells.get(a.col);
                let past = if a.pending {
                    cell.map_or(1, |c| c.width().columns().max(1))
                } else {
                    0
                };
                offsets[n] = Some(before + a.col + past);
            }
            // Measured only for the lines that hold a cursor.
            let reach = offsets.iter().flatten().copied().max().unwrap_or(0);
            let text = if offsets.iter().any(Option::is_some) {
                line_width(group)
            } else {
                0
            };
            let laid = relay_group(group, cols, if text > 0 { reach } else { 0 });
            report.relay_rows += laid.len() - 1;
            for (n, offset) in offsets.into_iter().enumerate() {
                let (Some(mut offset), Some(a)) = (offset, anchors[n].as_mut()) else {
                    continue;
                };
                done[n] = true;
                if text == 0 {
                    a.row = out.len();
                    a.col = a.col.min(cols - 1);
                    continue;
                }
                let pending = a.pending;
                let mut index = 0;
                while index + 1 < laid.len() {
                    let width = laid[index].full_width();
                    if offset < width || (pending && offset == width) {
                        break;
                    }
                    offset -= width;
                    index += 1;
                }
                a.row = out.len() + index;
                a.pending = offset >= cols && self.modes.autowrap;
                a.col = offset.min(cols - 1);
            }
            moved |= out.len() + brought_back != i || laid.len() != len;
            out.extend(laid);
            i += len;
        }
        (out, moved)
    }
}

/// The columns the text of one logical line takes.
fn line_width(rows: &[Line]) -> usize {
    rows.iter()
        .enumerate()
        .map(|(n, l)| {
            if n + 1 < rows.len() || l.wrapped {
                l.full_width()
            } else {
                l.content()
                    .iter()
                    .map(|(c, _, _)| c.width().columns().max(1))
                    .sum()
            }
        })
        .sum()
}

/// Re-lays **one group** of rows — one logical line — at `new_cols`.
///
/// A group is the rows a logical line was printed on: the first row's
/// `wrapped` flag says that the next row continues it, and so on until a
/// row that does not.
///
/// ## Why it is a function of its own
///
/// The **screen** re-lays its rows when the window is resized, and the
/// **history** re-lays its rows when the width changes under it. The two
/// have to lay a group out **the same way**, or the history and the screen
/// would disagree about where a line breaks — and the disagreement would
/// only show up when a person scrolled back and compared a line with the one
/// they had read on the screen.
///
/// The rules it keeps, and why:
///
/// * a row that **continues** is full — the wrap happens when a character
///   is written into the last column, so every cell of it was written, and
///   its last cell is therefore a character the program printed. A **space**
///   is a character, even though it is blank, so a continuing row is read
///   with [`Line::full_content`] and not with [`Line::content`]: the second
///   one cannot see a space and would give up the space the row ends with.
///   The **last** row of the group is the other case — it ends the logical
///   line, and the cells after its last character are the padding the width
///   created, which is not content;
/// * a wide character never ends in the last column without its
///   continuation;
/// * the cluster and the link of a cell are written **after** the cell: the
///   cell that was copied carries the index of the **old** row's extra, and
///   the extra of the new row lives at the new column.
///
/// A row that continues is exactly as long as what it holds, so the room a
/// wide character left behind never turns into a space. `reach` asks for blank
/// cells up to that column, so that a cursor past the text keeps its place.
pub(crate) fn relay_group(rows: &[Line], new_cols: usize, reach: usize) -> Vec<Line> {
    // The `OSC 133` marks of the group, gathered onto its **first** row.
    //
    // The first row is where they were to begin with (a mark is written on
    // the first row of its logical line), and the group's `B` offset counts
    // **cells of content**, which a re-lay does not change: the same content
    // is laid out in different rows, and the cell the offset names is the
    // same cell.
    let mut marks = LineMarks::default();
    for (n, l) in rows.iter().enumerate() {
        if n == 0 {
            marks.prompt = l.marks.prompt;
            marks.command_col = l.marks.command_col;
        }
        if l.marks.output {
            marks.output = true;
        }
        if l.marks.exit.is_some() {
            marks.exit = l.marks.exit;
        }
    }

    let mut content: Vec<(Cell, Option<Box<str>>, Option<u32>)> = Vec::new();
    for (n, l) in rows.iter().enumerate() {
        let continues = n + 1 < rows.len() || l.wrapped;
        content.extend(if continues {
            l.full_content()
        } else {
            l.content()
        });
    }

    let width: usize = content
        .iter()
        .map(|(c, _, _)| c.width().columns().max(1))
        .sum();
    content.extend((width..reach).map(|_| (Cell::default(), None, None)));

    let mut out: Vec<Line> = Vec::new();
    let mut row = Line::blank(new_cols);
    let mut col = 0usize;
    for (c, cluster, link) in content {
        let w = c.width().columns().max(1);
        if col > 0 && col + w > new_cols {
            // It does not fit in this row: a wide character must never end in
            // the last column without a continuation.
            row.cells.truncate(col);
            row.wrapped = true;
            out.push(row);
            row = Line::blank(new_cols);
            col = 0;
        }
        row.pad_to(col + w);
        {
            let cell = row.cell_mut(col as u16);
            *cell = c;
            if cell.is_continuation() {
                cell.set_width(CellWidth::Normal);
            }
        }
        if let Some(t) = cluster {
            row.set_cluster(col as u16, t.to_string());
        }
        if let Some(id) = link {
            row.set_link(col as u16, id);
        }
        for k in 1..w {
            row.pad_to(col + k);
            let cont = row.cell_mut((col + k) as u16);
            cont.set_ch(' ');
            cont.set_width(CellWidth::Continuation);
            cont.set_fg(c.fg());
            cont.set_bg(c.bg());
            cont.set_attrs(c.attrs());
        }
        col += w;
    }
    row.wrapped = rows.last().is_some_and(|l| l.wrapped);
    if row.wrapped && col > 0 {
        row.cells.truncate(col);
    }
    out.push(row);
    let from_reflow = rows.iter().any(|l| l.from_reflow);
    for line in &mut out {
        line.from_reflow = from_reflow;
    }
    if let Some(first) = out.first_mut() {
        first.marks = marks;
    }
    out
}
