//! ## What this is
//!
//! A selection is **two places and a mode**. It is not a set of cells, not a list of
//! rows and not a copy of the text.
//!
//! * [`Point`] — a place: the line's **stable id** and the column.
//! * [`SelectionMode`] — **Stream** (a run of text), **Block** (a rectangle)
//!   or **Line** (whole rows).
//! * [`Selection`] — the anchor, the head, the mode and the **epoch** it was
//!   taken under.
//!
//! ## Why the id and not the index
//!
//! A position in the history is an index from the oldest line, and **the index
//! slides**: the limit trims the oldest line as output arrives, and every line
//! after it moves one place nearer the front. A selection stored as an index
//! therefore ends up pointing at **other text** — the worst kind of bug,
//! because it looks right until the moment it is copied. The stable id
//! ([`crate::LineId`]) names the same line while the lines around it come and
//! go, and the grid answers `None` for a line that was trimmed away — so a
//! selection whose text is gone is **dropped**, not moved.
//!
//! ## Why an epoch
//!
//! A **width change** re-lays the rows: a logical line printed on three rows
//! is printed on five at a narrower width, so the ids of the rows after it
//! move. The grid carries a `reflow_epoch` that is bumped by every re-lay, and
//! a selection taken under another epoch is **dropped** rather than applied to
//! text that has moved. That is the same rule the search's matches follow.
//!
//! ## The rules of the text
//!
//! 1. **A row that continues into the next one joins it without a newline** —
//!    a wrapped line is copied as the one line it is.
//! 2. **Every other row ends in `\n`**, except the last.
//! 3. **The trailing blanks of a row are dropped** — the padding of a row is
//!    not text. A row that *continues* into the next one keeps them: there
//!    the row is full of content and a blank in it is the program's own.
//! 4. **A wide character is copied once** — it occupies two cells, and the
//!    second one is a continuation, not a character.
//! 5. **Block mode takes the same column range of every row and does not join
//!    wraps** — a rectangle is a rectangle, and a wrapped row inside it is
//!    still a row of its own.
//!
//! ## What the id does **not** promise
//!
//! An id names a **row**, and the history's rows are immutable once they are
//! pushed — so an id in the history always names the same text. The **screen's**
//! rows are live: a program that rewrites a row in place (the shell's prompt
//! line, a full-screen program) changes the text under the id, exactly as it
//! changes the text on the screen. A selection over a rewritten row therefore
//! copies what the row holds **now** — the same thing a person sees, and the
//! same thing every terminal does. What the id buys is the thing an index
//! cannot: the selection does not **move** to other text when the lines around
//! it are trimmed, and it is **dropped** when its own text is gone.
//!
//! ## The rules of the words
//!
//! A word is a run of **word characters** — the Unicode letters and digits, the
//! underscore — and of the characters the person configured as joining. The schema's
//! `terminal.double_click_word_chars` names the characters that are **part of** a
//! word, so `/usr/local/bin`, `web-1.example.com` and `root@192.0.2.10` are one word
//! each and a path is one click.
//!
//! A word is looked for in the whole **logical line**, so a token that is
//! longer than the window is one word and not one word per row.

use crate::grid::{Grid, Line, LineId};
use std::cell::Cell;
use std::cmp::Ordering;
use unicode_segmentation::UnicodeSegmentation;

thread_local! {
    /// How many times the text of a selection has been built **on this thread**.
    ///
    /// The counter is per thread on purpose: the tests of one binary run in
    /// parallel threads, and a global counter would make the count a fact
    /// about the machine rather than about the copy. The rule the counter
    /// exists for is that the text of a copy is built
    /// **once** — and a rule that cannot be counted cannot be kept.
    static TEXT_BUILDS: Cell<u64> = const { Cell::new(0) };
}

/// How many times the text of a selection has been built **on this thread**.
pub fn text_builds() -> u64 {
    TEXT_BUILDS.with(|c| c.get())
}

/// Puts the counter of [`text_builds`] back to zero.
pub fn reset_text_builds() {
    TEXT_BUILDS.with(|c| c.set(0));
}

/// A place in the terminal's text.
///
/// The line is named by its **stable id** and not by an index, so the place
/// keeps naming the same text while other lines come and go.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Point {
    /// The line, by its stable id.
    pub line: LineId,
    /// The cell column in that line.
    pub col: u16,
}

impl Point {
    /// The place at a column of a line.
    pub fn new(line: LineId, col: u16) -> Self {
        Self { line, col }
    }
}

/// Two places, compared as **places in the text**.
///
/// Within one epoch an id is `dropped + the line's index from the oldest`, and
/// the index is the line's place in the text — the history's rows first, the
/// screen's rows after them. The ids are therefore increasing in the order the
/// lines were printed, and the comparison is the reading order: a place on an
/// earlier line is **less** than a place on a later one, and on the same line
/// the smaller column is the earlier one.
///
/// Across an epoch that is **not** true — a re-lay permutes the rows — which
/// is exactly why the epoch is part of a selection and why
/// [`Selection::is_valid_for`] refuses a selection taken under another one.
fn place_cmp(a: Point, b: Point) -> Ordering {
    a.line.0.cmp(&b.line.0).then_with(|| a.col.cmp(&b.col))
}

/// What a selection covers.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SelectionMode {
    /// A run of text: from the anchor to the head, in the reading order.
    ///
    /// A wrapped row and the row it continues into are **one** line of text.
    Stream,
    /// A rectangle: the same column range of every row between the two.
    ///
    /// The rows of a wrapped pair are **not** joined — a rectangle is rows.
    Block,
    /// Whole rows: the logical line a triple click names.
    Line,
}

/// The text of a selection, and what it cost to read it.
///
/// A copy of a million lines that is going to be refused must cost the limit
/// (10 MB) and not the size of the selection.
///
/// The walk that reads the rows says **how many rows it read**, so the bound
/// is an **instrument** and not a claim.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BoundedText {
    /// The text that was read.
    ///
    /// When the limit was passed, this is the **tail** of the selection — the
    /// newest rows — and it is **not** the text of the copy: the copy was
    /// refused and nothing is written.
    pub text: String,
    /// How many bytes the text has.
    pub bytes: usize,
    /// How many rows the walk read.
    pub rows_read: usize,
    /// Whether the size passed the limit.
    pub over_limit: bool,
    /// Whether the selection was valid for the grid it was read from.
    ///
    /// A selection whose rows were re-laid by a width change, or whose lines
    /// were trimmed, has **no** text — and it must not answer with other
    /// text.
    pub valid: bool,
}

/// A selection: two places, a mode and the epoch it was taken under.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Selection {
    /// Where the drag began.
    pub anchor: Point,
    /// Where the drag ended.
    pub head: Point,
    /// What the selection covers.
    pub mode: SelectionMode,
    /// The grid's `reflow_epoch` when the selection was made.
    pub epoch: u32,
}

impl Selection {
    /// A selection between two places, taken under an epoch.
    ///
    /// The epoch is the grid's `reflow_epoch` **at the moment the selection was
    /// made**; a selection taken under another one is not valid
    /// ([`Selection::is_valid_for`]).
    pub fn new(anchor: Point, head: Point, mode: SelectionMode, epoch: u32) -> Self {
        Self {
            anchor,
            head,
            mode,
            epoch,
        }
    }

    /// A selection between two places, taken under the grid's **current** epoch.
    ///
    /// The epoch is read from the grid, so a selection cannot be made under an
    /// epoch the grid has already left.
    pub fn of(grid: &Grid, anchor: Point, head: Point, mode: SelectionMode) -> Self {
        Self::new(anchor, head, mode, grid.reflow_epoch())
    }

    /// Moves the head of the selection — the drag's other end.
    pub fn extend_to(&mut self, point: Point) {
        self.head = point;
    }

    /// Whether the selection still means what it meant when it was made.
    ///
    /// It does not when **the epoch moved** (the rows were re-laid, so the ids
    /// name other text) or when **one of its lines was trimmed away** (the
    /// text is gone). A selection that is not valid is dropped rather than
    /// moved: a selection that pointed at other text would be worse than none.
    pub fn is_valid_for(&self, grid: &Grid) -> bool {
        self.epoch == grid.reflow_epoch()
            && grid.line(self.anchor.line).is_some()
            && grid.line(self.head.line).is_some()
    }

    /// The two ends in the **reading order**: the earlier place first.
    fn ordered(&self) -> (Point, Point) {
        if place_cmp(self.anchor, self.head) == Ordering::Greater {
            (self.head, self.anchor)
        } else {
            (self.anchor, self.head)
        }
    }

    /// The column range of one row of the selection, `end` **exclusive**.
    ///
    /// `None` when the row is not part of the selection.
    ///
    /// The caller passes the row's width, because the **history's** rows keep
    /// the width they were printed at and the screen's rows the width of the
    /// window.
    pub fn spans_for_row(&self, id: LineId, cols: u16) -> Option<(u16, u16)> {
        let (first, last) = self.ordered();
        if id.0 < first.line.0 || id.0 > last.line.0 {
            return None;
        }
        let (lo, hi) = match self.mode {
            SelectionMode::Line => (0, cols),
            SelectionMode::Block => {
                let lo = self.anchor.col.min(self.head.col);
                let hi = self.anchor.col.max(self.head.col) + 1;
                (lo, hi)
            }
            SelectionMode::Stream => {
                if first.line == last.line {
                    (first.col, last.col + 1)
                } else if id == first.line {
                    (first.col, cols)
                } else if id == last.line {
                    (0, last.col + 1)
                } else {
                    (0, cols)
                }
            }
        };
        Some((lo.min(cols), hi.min(cols)))
    }

    /// The text of the selection.
    ///
    /// The rows are walked **once**, through the terminal's own walk, and
    /// they are the selection's own rows and no others — because the history
    /// may hold a hundred thousand lines.
    ///
    /// The walk hands the rows over **newest first** and the parts are
    /// reversed at the end, so the text is the rows in the reading order —
    /// the same text, byte for byte, as the row-at-a-time walk this
    /// replaces.
    ///
    /// A selection that is not valid for this grid copies **nothing**: a
    /// selection whose lines are gone must not answer with other text.
    pub fn text(&self, grid: &Grid) -> String {
        self.text_bounded(grid, 0).text
    }

    /// The text of the selection, **bounded** by a limit in bytes.
    ///
    /// The walk reads the rows **newest first** and **stops** as soon as the
    /// size passes the limit, so a copy of a million lines that is going to be
    /// refused costs the limit and not the size of the selection.
    ///
    /// ## What the answer carries
    ///
    /// * `text` — the text that was read. When the limit was passed, it is the
    ///   **tail** of the selection (the newest rows), and it is **not** the
    ///   text of the copy: the copy was refused and nothing is written.
    /// * `bytes` — how many bytes the text has.
    /// * `rows_read` — how many rows the walk read. This is the
    ///   **instrument**: a bound that cannot be counted is a claim.
    /// * `over_limit` — whether the size passed the limit.
    /// * `valid` — whether the selection was valid for this grid at all. A
    ///   selection whose rows were re-laid or trimmed has **no** text, and it
    ///   must not answer with other text.
    ///
    /// A limit of `0` means **no limit**, the schema's own wording.
    pub fn text_bounded(&self, grid: &Grid, limit: usize) -> BoundedText {
        TEXT_BUILDS.with(|c| c.set(c.get() + 1));
        let mut answer = BoundedText::default();
        if !self.is_valid_for(grid) {
            return answer;
        }
        answer.valid = true;
        let (first, last) = self.ordered();
        let dropped = grid.scrollback().dropped();
        // The rows' places in the terminal, counted from the oldest row it
        // still has.
        let rel_first = first.line.0.saturating_sub(dropped) as usize;
        let rel_last = last.line.0.saturating_sub(dropped) as usize;
        let mut parts: Vec<(usize, usize, bool)> = Vec::new();
        // One buffer for every row's text: a copy of a million lines is a
        // million rows, and a string per row is a million allocations.
        let mut buffer = String::new();
        // The newlines between the rows read so far. The walk is newest
        // first, so the newline **between** two rows is decided by the
        // **older** one: the row that joins the next one contributes none.
        let mut newlines = 0usize;
        grid.for_each_row_rev_until(rel_first, rel_last, |rel, line| {
            let line_id = LineId(dropped + rel as u64);
            let len = line.cells().len() as u16;
            let (lo, hi) = self.segment(first, last, line_id, len);
            let lo = widen_over_a_wide_character(line, lo);
            let start = buffer.len();
            line.push_text_range(lo, hi, &mut buffer);
            // A row that **continues into the next one** is joined with it: the
            // wrap is not a line break, so the two are one line of text. Block
            // mode does not join them — a rectangle is rows.
            //
            // A row that continues is **full**, so its cells are all content
            // and its trailing spaces are the program's own; a row that ends a
            // logical line is padded, and the padding is not text.
            let continues = line.is_wrapped();
            let mut end = buffer.len();
            if !continues {
                // The row's own trailing blanks — and **only** its own: the
                // row before it may end in blanks that are its own.
                while end > start && buffer.as_bytes()[end - 1] == b' ' {
                    end -= 1;
                }
                buffer.truncate(end);
            }
            // The join happens only when the next row is in the selection too.
            let joins_next =
                continues && line_id.0 < last.line.0 && !matches!(self.mode, SelectionMode::Block);
            // The newline between this row and the **newer** row the walk
            // read before it: the older row decides it.
            if !parts.is_empty() && !joins_next {
                newlines += 1;
            }
            parts.push((start, end, joins_next));
            answer.rows_read += 1;
            // The bound: the walk **stops** here, and the copy is refused.
            if limit > 0 && buffer.len() + newlines > limit {
                answer.over_limit = true;
                return false;
            }
            true
        });
        // The walk hands the rows over newest first; the text is the rows in
        // the reading order.
        let mut out = String::with_capacity(buffer.len() + parts.len());
        for (i, (start, end, joins_next)) in parts.iter().rev().enumerate() {
            out.push_str(&buffer[*start..*end]);
            if i + 1 < parts.len() && !joins_next {
                out.push('\n');
            }
        }
        answer.bytes = out.len();
        answer.text = out;
        answer
    }

    /// The column range of one row, `end` **exclusive**, before it is clamped
    /// to the row's own length.
    fn segment(&self, first: Point, last: Point, id: LineId, len: u16) -> (u16, u16) {
        match self.mode {
            SelectionMode::Line => (0, len),
            SelectionMode::Block => {
                let lo = self.anchor.col.min(self.head.col);
                let hi = self.anchor.col.max(self.head.col) + 1;
                (lo.min(len), hi.min(len))
            }
            SelectionMode::Stream => {
                if first.line == last.line {
                    (first.col.min(len), last.col.min(len) + 1)
                } else if id == first.line {
                    (first.col.min(len), len)
                } else if id == last.line {
                    (0, last.col.min(len) + 1)
                } else {
                    (0, len)
                }
            }
        }
    }
}

/// Moves the start of a range **back** over a wide character.
///
/// A wide character occupies two cells and the second one is a continuation,
/// not a character. A range that begins at the continuation would copy
/// **nothing** of the character; the range grows back by one cell so the
/// character is copied **once** (the module's rule 4).
fn widen_over_a_wide_character(line: &Line, lo: u16) -> u16 {
    if lo == 0 {
        return lo;
    }
    match line.cells().get(lo as usize) {
        Some(cell) if cell.width().is_continuation() => lo - 1,
        _ => lo,
    }
}

/// One **grapheme cluster** of the logical line, with the cells it covers.
///
/// A cluster is UAX #29's unit: a letter with its combining marks, an emoji
/// with its ZWJ and its skin tone, a flag of two regional indicators. The
/// cluster is **never** taken apart — a double click that lands inside one
/// takes the whole of it.
struct Cluster {
    /// The cluster's text.
    text: String,
    /// The first cell of the cluster.
    start: Point,
    /// The last cell of the cluster.
    ///
    /// It is the same cell as [`Cluster::start`] for most clusters, and a
    /// **different** one for the clusters that the grid spreads over two
    /// cells: a flag is two regional indicators and the grid gives each of
    /// them a cell of its own.
    end: Point,
}

/// The grapheme clusters of the logical line, with the cells each one covers.
///
/// The clusters are **UAX #29's**, through `unicode-segmentation` — the crate
/// this package already declares. The grid keeps a cluster in a cell when it
/// can (a letter with its combining marks is one cell), but not always: a
/// flag is two characters, and the two of them are one cluster to a person
/// who points at them.
fn clusters(grid: &Grid, rows: &[LineId]) -> Vec<Cluster> {
    // The text of the logical line, with the place every cell's text begins.
    let mut text = String::new();
    let mut cells: Vec<(usize, Point)> = Vec::new();
    for id in rows {
        let Some(line) = grid.line(*id) else {
            continue;
        };
        for (col, cell) in line.cells().iter().enumerate() {
            if cell.width().is_continuation() {
                continue;
            }
            let col = col as u16;
            cells.push((text.len(), Point::new(*id, col)));
            match line.cluster(col) {
                // The cell's own text: the character with its combining marks.
                Some(cluster) => text.push_str(cluster),
                None => text.push(cell.ch()),
            }
        }
    }
    let mut out = Vec::new();
    for (offset, grapheme) in text.grapheme_indices(true) {
        let end = offset + grapheme.len();
        // The cell the cluster starts in: the last cell whose text begins at
        // or before the cluster's first byte.
        let Some(first) = cells
            .partition_point(|&(at, _)| at <= offset)
            .checked_sub(1)
        else {
            continue;
        };
        // The cell it ends in: the last cell whose text begins before the
        // cluster's last byte.
        let Some(last) = cells.partition_point(|&(at, _)| at < end).checked_sub(1) else {
            continue;
        };
        out.push(Cluster {
            text: grapheme.to_string(),
            start: cells[first].1,
            end: cells[last].1,
        });
    }
    out
}

/// The cluster the pointer is on.
///
/// The cluster that **covers** the column, not the first one after it: a
/// person who points at the second half of a wide character, at the second
/// regional indicator of a flag or at a combining mark means that cluster.
///
/// A pointer past the text of its row is on the **last** cluster of the row,
/// which is what a click in the empty space after a word selects today.
fn cluster_at(clusters: &[Cluster], point: Point) -> Option<usize> {
    for (index, cluster) in clusters.iter().enumerate() {
        if cluster.start.line == point.line
            && cluster.start.col <= point.col
            && point.col <= cluster.end.col
        {
            return Some(index);
        }
    }
    clusters
        .iter()
        .rposition(|cluster| cluster.start.line == point.line)
}

/// Whether a cluster is **part of a word**.
///
/// The base rule: Unicode letters, digits and `_`, read through the
/// cluster — so a letter with a combining mark is one word character and not
/// two, and a word is never broken in the middle of a grapheme.
///
/// The joining characters (`terminal.double_click_word_chars`) are **part of**
/// a word as well, so a path, a host name and `user@host` are one click each.
/// A joining character is a character of its own: the `.` of `a.b` joins the
/// word, and the `.` of a cluster that carries more is not a word character.
fn is_word_cluster(cluster: &Cluster, joining: &str) -> bool {
    let mut chars = cluster.text.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if cluster
        .text
        .chars()
        .any(|c| c.is_alphanumeric() || c == '_')
    {
        return true;
    }
    cluster.text.chars().count() == 1 && joining.contains(first)
}

/// The rows of the **logical line** a row belongs to, oldest first.
///
/// A logical line is the run of rows a wrapped line takes: the rows before it
/// that continue into it and the rows after it that it continues into. The run
/// stops at a row with no content, because a row that continues into a row
/// nothing was written on is the end of the line **for now**.
fn logical_rows(grid: &Grid, id: LineId) -> Vec<LineId> {
    let first_id = grid.first_line_id().0;
    let mut first = id.0;
    // A row that continues into this one is part of the same logical line.
    while first > first_id {
        let Some(prev) = grid.line(LineId(first - 1)) else {
            break;
        };
        if !prev.is_wrapped() || row_is_empty(&prev) {
            break;
        }
        first -= 1;
    }
    let mut last = id.0;
    while let Some(line) = grid.line(LineId(last)) {
        if !line.is_wrapped() {
            break;
        }
        let Some(next) = grid.line(LineId(last + 1)) else {
            break;
        };
        if row_is_empty(&next) {
            break;
        }
        last += 1;
    }
    (first..=last).map(LineId).collect()
}

/// Whether a row carries nothing at all.
fn row_is_empty(line: &Line) -> bool {
    line.cells().iter().all(|c| c.is_blank())
}

/// The word around a place, and the places of its two ends.
///
/// A word is a run of **word characters**: the Unicode letters and digits, the
/// underscore, and the characters handed in as `joining`.
///
/// The unit is the **grapheme cluster** (UAX #29), not the character: a
/// letter with its combining mark, an emoji with its ZWJ and a flag of two
/// regional indicators are one thing to a person who points at them, and a
/// word is never broken inside one of them.
///
/// The joining characters are read as **joining**: the schema's
/// `terminal.double_click_word_chars` names the characters that are **part of**
/// a word, so `/usr/local/bin`, `web-1.example.com` and `root@192.0.2.10` are
/// one word each and a path is one click — which is what every terminal that
/// has such a setting does.
///
/// A cluster that is **not** part of a word and is **more than one character**
/// is selected **as itself**: a flag and a ZWJ emoji are things on the screen,
/// and a double click takes the whole of one. A single character that is not
/// part of a word — a space, a comma — selects nothing, as it always did.
///
/// The word is looked for in the whole **logical line**, so a token longer
/// than the window is one word and not one word per row.
///
/// The two ends are **inclusive**: the first place is the word's first
/// character and the second is its last.
pub fn word_at(grid: &Grid, point: Point, joining: &str) -> (Point, Point) {
    let rows = logical_rows(grid, point.line);
    let clusters = clusters(grid, &rows);
    let Some(index) = cluster_at(&clusters, point) else {
        return (point, point);
    };
    if is_word_cluster(&clusters[index], joining) {
        // The run of word clusters around the clicked one.
        let mut start = index;
        while start > 0 && is_word_cluster(&clusters[start - 1], joining) {
            start -= 1;
        }
        let mut end = index;
        while end + 1 < clusters.len() && is_word_cluster(&clusters[end + 1], joining) {
            end += 1;
        }
        return (clusters[start].start, clusters[end].end);
    }
    // Not a word: a cluster of more than one character is a **thing** the
    // person pointed at, and it is taken whole.
    if clusters[index].text.chars().count() > 1 {
        return (clusters[index].start, clusters[index].end);
    }
    (point, point)
}

/// The whole **logical line** around a place, and the places of its two ends.
///
/// The first end is the **first cell of the first row** and the second is the
/// **last cell of the last row** — so a triple click selects every row of a
/// wrapped line and not only the row the pointer was on.
pub fn line_at(grid: &Grid, point: Point) -> (Point, Point) {
    let rows = logical_rows(grid, point.line);
    let first = rows.first().copied().unwrap_or(point.line);
    let last = rows.last().copied().unwrap_or(point.line);
    let start = Point::new(first, 0);
    let end_col = last_content_col(grid, last);
    let end = Point::new(last, end_col);
    (start, end)
}

/// The column of the last cell of a row that carries something.
fn last_content_col(grid: &Grid, id: LineId) -> u16 {
    let Some(line) = grid.line(id) else {
        return 0;
    };
    let cells = line.cells();
    for (col, cell) in cells.iter().enumerate().rev() {
        if !cell.is_blank() {
            return col as u16;
        }
    }
    0
}
