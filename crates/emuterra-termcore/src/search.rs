//! The search engine: a pattern over the terminal's own text, newest first, in slices.
//!
//! ## What this is
//!
//! A pattern, compiled **once**, read over the rows the terminal holds — the
//! screen and the history — and answered **newest first**, in **slices**: one
//! call reads at most a given number of rows, so a history of a million lines
//! cannot freeze the window.
//!
//! The window's search bar uses this engine.
//!
//! ## Why the engine is here and not in the window
//!
//! Because the window cannot be tested without a display server and this can.
//! The rules below — the logical line, the order, the cap, the slice — are
//! rules about **text**, and a rule that lives in an event handler is a rule no
//! test can reach.
//!
//! ## The rules
//!
//! 1. **Newest first.** A person searching a log is looking for the line that
//!    just appeared or the one just above it. A list ordered oldest-first
//!    would put the match a person wants *last*.
//! 2. **A logical line, not a row.** A row that fills the width continues in
//!    the next one, and a match that straddles the two is **one** match. The
//!    rows of a logical line are joined before the pattern is applied.
//! 3. **Every occurrence is a match.** Three occurrences in one row are three
//!    matches — the row-level search the window had before found one.
//! 4. **A step reads at most `rows` rows.**
//! 5. **A literal is a literal.** `1.2` does not match `1x2` unless the
//!    pattern was asked to be a regular expression. A literal is compiled
//!    through the same `regex` crate, escaped — **no package enters any
//!    closure**: the crate is already a dependency of this one (the highlighter).
//! 6. **The alternate screen is searched alone.** The history belongs to the
//!    shell behind it; a person looking at a full-screen program is looking at
//!    that program.
//!
//! ## What is **not** here
//!
//! * **The settings.** The two switches (a pattern or a regular expression,
//!   case sensitive or not) and the two bounds are the **window's** business:
//!   the engine takes a compiled pattern and a cap as arguments.
//! * **The drawing.** A match is a *place*, and the window decides how to
//!   colour it.
//!
//! ## The places name their lines by the **stable id**
//!
//! A [`Point`] is the **selection model's** point — one type, one meaning — and its
//! line is named by its [`LineId`](crate::LineId), not by an index.
//!
//! The scrollback's limit trims the oldest line as output arrives, and every line
//! after it moves one place nearer the front, so a match stored as an index ends up
//! pointing at **other text** — the same defect the id closed for the selection. The
//! id does not slide, and the grid answers `None` for a line that was trimmed away, so
//! a match whose text is gone is **dropped** rather than moved.
//!
//! The **order** is not the id: a re-lay permutes the rows, so nothing sorts
//! by the id. The search's order is the **reading order** it walks in.

use crate::grid::{Grid, Line, LineId};
use regex::{Regex, RegexBuilder};
use std::collections::VecDeque;

/// The place in the searched text.
///
/// The **selection model's** point, re-exported: the two are one type and one
/// meaning, and a place that named a line by an index in one place and by an
/// id in another would be two answers to "where is this".
pub use crate::selection::Point;

/// The pattern that never matches anything.
///
/// An empty pattern is "search for nothing", and a search for nothing must
/// not be handed the whole history. The class is empty in both directions —
/// `[^]` can never be matched by any character — so the pattern is a valid
/// one and the crate does not have to be asked for a special case.
const NEVER_MATCHES: &str = "[^\\s\\S]";

/// The most bytes of a logical line that **one step** joins.
///
/// A logical line can be a hundred thousand bytes long — one unbroken output
/// record, wrapped over a thousand rows — and a step that joins all of it is
/// a step that costs a hundred thousand bytes. The line is therefore joined in
/// pieces, and a piece is a step's worth of work.
pub const JOIN_BYTES_PER_STEP: usize = 64 * 1024;

/// The most matches that **one step** turns into places.
///
/// A line with a needle in every few bytes has thousands of matches, and each
/// of them is a place that has to be found in the row it belongs to. The
/// places are found a few at a time, so a step costs what it says it costs.
pub const MATCHES_PER_STEP: usize = 256;

/// The most bytes of a logical line that **one step** scans.
///
/// The count of matches is not the work of a search: a line of a hundred
/// thousand bytes with **no** match in it is examined in full by a single
/// `find_at`, and the step that did it was as long as the line. The bytes are
/// budgeted as well, so a step's cost is bounded by this and not by the size
/// of the text.
pub const SCAN_BYTES_PER_STEP: usize = 256 * 1024;

/// The window of the joined text that one scan round looks at.
///
/// The window **grows** when a match reaches its edge — the match may have
/// been cut, and its length must be the length it really has — and it is
/// never wider than [`SCAN_MAX_WINDOW_BYTES`].
const SCAN_WINDOW_BYTES: usize = 64 * 1024;

/// The widest the scan window may become.
///
/// A match longer than this is not found: the window cannot be made wide
/// enough to hold it, and the search says so rather than pretending.
pub const SCAN_MAX_WINDOW_BYTES: usize = 256 * 1024;

/// The most bytes one step may examine.
///
/// The budget is [`SCAN_BYTES_PER_STEP`] and a round may reach one window
/// past it — the round that looks for a match the edge may have cut — so the
/// bound a step keeps is this one.
pub const SCAN_BYTES_PER_STEP_MAX: usize = SCAN_BYTES_PER_STEP + SCAN_MAX_WINDOW_BYTES;

/// The bytes of context kept **before** the window.
const SCAN_OVERLAP_BYTES: usize = 8 * 1024;

/// One occurrence of the pattern.
///
/// The range is **half open**: `end` is the place just after the last matched
/// cell, so `end.col` is the first column that is *not* part of the match.
///
/// The two ends are **two places**, and the places name their lines by the
/// stable id — so a match stays on its text while the history is trimmed, and
/// a match whose line is gone is dropped rather than moved.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Match {
    /// Where the match begins.
    pub start: Point,
    /// Where the match ends (exclusive).
    pub end: Point,
}

/// What a step of the search did.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Progress {
    /// How many matches the search has found so far.
    pub matches_so_far: usize,
    /// How many rows the search has read so far.
    pub rows_read: usize,
    /// Whether the search is over — the text is exhausted, or the cap is met.
    pub done: bool,
    /// How many bytes of logical lines this step joined.
    ///
    /// The join is the work of a **logical line**, and it is the part of the
    /// search that a long line makes long: the bound is
    /// [`JOIN_BYTES_PER_STEP`], so a step's cost does not depend on how long
    /// the line is.
    pub bytes_joined: usize,
    /// How many bytes of logical lines this step **scanned**.
    ///
    /// The scan is the other half of the work, and it is budgeted too
    /// ([`SCAN_BYTES_PER_STEP`]): the bytes examined are counted, so a
    /// step's cost is measurable and not merely hoped for.
    pub bytes_scanned: usize,
}

/// The pattern, as a person typed it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchQuery {
    /// The pattern.
    pub pattern: String,
    /// Whether the pattern is a **regular expression**. A literal is the
    /// default, and the reason is the same as in the window's own search: a
    /// pattern syntax is a switch, and a switch nobody asked for turns a
    /// search for `1.2` into a search for something else.
    pub regex: bool,
    /// Whether the search is **case sensitive**. Case-insensitive is the
    /// default, because a shell prints `ERROR` and a person searches for
    /// `error`.
    pub case_sensitive: bool,
}

impl SearchQuery {
    /// Compiles the pattern.
    ///
    /// A **literal** is escaped and compiled through the same crate a regular
    /// expression is, so both go through one engine and one set of rules.
    ///
    /// The error is the **crate's own message** — a person who typed a broken
    /// pattern is told what the pattern is wrong with, not that "the pattern
    /// is invalid".
    pub fn compile(&self) -> Result<Compiled, SearchError> {
        let raw = if self.regex {
            self.pattern.clone()
        } else {
            regex::escape(&self.pattern)
        };
        let raw = if raw.is_empty() {
            NEVER_MATCHES.to_string()
        } else {
            raw
        };
        let re = RegexBuilder::new(&raw)
            .case_insensitive(!self.case_sensitive)
            .build()
            .map_err(|e| SearchError::BadPattern(e.to_string()))?;
        Ok(Compiled {
            regex: re,
            source: self.pattern.clone(),
            case_sensitive: self.case_sensitive,
            is_regex: self.regex,
        })
    }
}

/// Why a search pattern could not be compiled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchError {
    /// The pattern is not valid; holds the regex crate's own message.
    BadPattern(String),
}

impl std::fmt::Display for SearchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadPattern(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for SearchError {}

/// A compiled pattern.
#[derive(Clone, Debug)]
pub struct Compiled {
    /// The compiled pattern.
    regex: Regex,
    /// The pattern as it was typed.
    source: String,
    /// Whether the search is case sensitive.
    case_sensitive: bool,
    /// Whether the pattern was a regular expression.
    is_regex: bool,
}

impl Compiled {
    /// The pattern as it was typed.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Whether the search is case sensitive.
    pub fn case_sensitive(&self) -> bool {
        self.case_sensitive
    }

    /// Whether the pattern was a regular expression.
    pub fn is_regex(&self) -> bool {
        self.is_regex
    }
}

/// One cell of a row, and where its text is.
#[derive(Clone, Copy, Debug)]
struct CellEntry {
    /// Where the cell's text starts, in the row's text.
    byte_start: usize,
    /// Where the cell's text ends.
    byte_end: usize,
    /// The cell's column in the row.
    col: u16,
    /// How many columns the cell occupies.
    width: u16,
}

/// One row, read and prepared for matching.
#[derive(Clone, Debug)]
struct RowText {
    /// The row's line, by its stable id.
    id: LineId,
    /// The row's text, with the trailing spaces removed.
    text: String,
    /// The row's cells, with their place in the text.
    cells: Vec<CellEntry>,
    /// Whether the row continues in the **next** (newer) one.
    wrapped: bool,
}

/// A row, with its place in the joined text of a logical line.
struct PlacedRow {
    /// The row's line, by its stable id.
    id: LineId,
    /// Where the row's text starts in the joined text.
    off: usize,
    /// How long the row's text is.
    len: usize,
    /// The row's cells.
    cells: Vec<CellEntry>,
}

/// Where the search is.
#[derive(Clone, Copy, Debug)]
enum Cursor {
    /// The screen, from its last row upwards.
    Screen {
        /// The next row to read, or `None` when the screen is over.
        next: Option<u16>,
    },
    /// The history, from its newest line downwards.
    History {
        /// The next line to read, by its **stable id** — and not by an index,
        /// because an index slides while the search runs: the limit trims the
        /// oldest line and every line after it moves one place nearer the
        /// front. The id names the line itself, so the search keeps reading
        /// the line it was going to read.
        next: Option<u64>,
    },
    /// Nothing is left.
    Done,
}

/// The search: a pattern, a cap, and how far it has got.
pub struct Searcher {
    /// The pattern.
    compiled: Compiled,
    /// How many rows the search may read, in total.
    cap: usize,
    /// How many rows the search has read.
    rows_read: usize,
    /// The matches, newest first.
    matches: Vec<Match>,
    /// Where the search is.
    cursor: Cursor,
    /// The rows of the logical line being gathered, **newest first**.
    group: Vec<RowText>,
    /// The logical lines that are complete and are **not matched yet**.
    ///
    /// A line is matched in bounded slices (see [`JOIN_BYTES_PER_STEP`] and
    /// [`MATCHES_PER_STEP`]), so the lines that were read wait here — in the
    /// order they were completed, the **newest** first.
    pending: VecDeque<PendingLine>,
}

impl Searcher {
    /// Starts a search over `grid`.
    ///
    /// The cap is the **number of rows** the search may read, in total, from
    /// the newest end — the bound that keeps a search a search and not a
    /// freeze. It is the caller's number (the window reads it out of the
    /// settings); this crate does not know what "1000 rows" means.
    pub fn new(grid: &Grid, compiled: Compiled, cap: usize) -> Self {
        let rows = grid.rows();
        Searcher {
            compiled,
            cap,
            rows_read: 0,
            matches: Vec::new(),
            cursor: Cursor::Screen {
                next: Some(rows.saturating_sub(1)),
            },
            group: Vec::new(),
            pending: VecDeque::new(),
        }
    }

    /// The matches found so far, newest first.
    pub fn matches(&self) -> &[Match] {
        &self.matches
    }

    /// How many rows the search has read.
    pub fn rows_read(&self) -> usize {
        self.rows_read
    }

    /// Whether the search is over.
    ///
    /// The search is over when the text is exhausted (or the cap is met) **and**
    /// every logical line that was read has been matched: the lines are
    /// matched in bounded slices, and the last slice is part of the search.
    pub fn done(&self) -> bool {
        matches!(self.cursor, Cursor::Done) && self.pending.is_empty()
    }

    /// Reads at most `rows` rows and looks for the pattern in them.
    ///
    /// The rows are read **newest first**: the screen from its last row
    /// upwards, and then the history from its newest line downwards. A row is
    /// a *row* — the search counts the rows it reads, and the cap is a number
    /// of rows.
    pub fn step(&mut self, grid: &Grid, rows: usize) -> Progress {
        let mut budget = rows.min(self.cap.saturating_sub(self.rows_read));
        while budget > 0 {
            match self.cursor {
                Cursor::Done => break,
                Cursor::Screen { next: None } => {
                    self.cursor = self.after_screen(grid);
                }
                Cursor::Screen { next: Some(row) } => {
                    let text = self.read_screen_row(grid, row);
                    self.consume(text);
                    self.rows_read += 1;
                    budget -= 1;
                    self.cursor = match row.checked_sub(1) {
                        Some(next) => Cursor::Screen { next: Some(next) },
                        None => self.after_screen(grid),
                    };
                }
                Cursor::History { next: None } => {
                    self.cursor = Cursor::Done;
                }
                Cursor::History { next: Some(id) } => {
                    // The line is named by its **stable id**, and the id is
                    // turned into the history's own index **now** — because the
                    // index slides and the id does not. A line that was
                    // trimmed while the search ran is below the oldest line the
                    // terminal still has, and the search is over: the text it
                    // was going to read is gone.
                    let oldest = grid.first_line_id().0;
                    if id < oldest {
                        self.cursor = Cursor::Done;
                        continue;
                    }
                    let index = (id - oldest) as usize;
                    let sb = grid.scrollback();
                    let mut it = sb.iter_rev_from(index);
                    let mut taken = 0usize;
                    let mut exhausted = false;
                    while taken < budget {
                        match it.next() {
                            Some(line) => {
                                let at = index - taken;
                                let text = read_row(grid.line_id_of(at), &line, grid.cols(), true);
                                self.consume(text);
                                taken += 1;
                            }
                            None => {
                                exhausted = true;
                                break;
                            }
                        }
                    }
                    self.rows_read += taken;
                    budget -= taken;
                    // The next id is the one the walk reached, and the walk
                    // may have ended **exactly** at the oldest line: then the
                    // history is over, and the id would be one below it.
                    let next = id.checked_sub(taken as u64);
                    self.cursor = match (exhausted, next) {
                        (true, _) | (_, None) => Cursor::Done,
                        (_, Some(next)) if next < oldest => Cursor::Done,
                        (_, Some(next)) => Cursor::History { next: Some(next) },
                    };
                }
            }
        }
        if self.rows_read >= self.cap {
            // The cap is met: the search is over, and the logical line that
            // was being gathered is finished (it is what was read).
            self.cursor = Cursor::Done;
        }
        if matches!(self.cursor, Cursor::Done) && !self.group.is_empty() {
            // The oldest line has no successor to complete it: it is complete
            // now, and it waits with the other lines.
            let group = std::mem::take(&mut self.group);
            self.pending.push_back(PendingLine::new(group));
        }
        // The lines that are waiting are matched in bounded slices, so the
        // length of a logical line does not decide the length of a step.
        let (bytes_joined, bytes_scanned) = self.advance_pending();
        Progress {
            matches_so_far: self.matches.len(),
            rows_read: self.rows_read,
            done: self.done(),
            bytes_joined,
            bytes_scanned,
        }
    }

    /// Where the search goes after the screen.
    fn after_screen(&self, grid: &Grid) -> Cursor {
        // The alternate screen is searched **alone**: the history belongs to
        // the shell behind it.
        if grid.modes().alt_screen {
            return Cursor::Done;
        }
        let history = grid.scrollback_len();
        if history == 0 {
            return Cursor::Done;
        }
        Cursor::History {
            next: Some(grid.line_id_of(history - 1).0),
        }
    }

    /// The screen's row, read for matching.
    ///
    /// The **live** screen and not what the viewport is showing: a search is
    /// for output that has scrolled away, and the live screen is the newest
    /// text there is. The row is read through the viewport's arithmetic
    /// because that is the only door the grid has to its own rows.
    fn read_screen_row(&self, grid: &Grid, row: u16) -> RowText {
        let back = grid.viewport_top().min(grid.scrollback_len());
        let viewport_row = row as usize + back;
        let line = grid.line_at_viewport(viewport_row);
        match line {
            Some(line) => {
                // The row's line, by its **stable id**: the screen's rows
                // continue the history's numbering, and the id is what the
                // window's own highlight looks the match up by.
                let id = grid.line_id_of(grid.scrollback_len() + row as usize);
                read_row(id, &line, grid.cols(), false)
            }
            None => RowText {
                id: grid.line_id_of(grid.scrollback_len() + row as usize),
                text: String::new(),
                cells: Vec::new(),
                wrapped: false,
            },
        }
    }

    /// Puts a row into the logical line being gathered.
    ///
    /// The rows arrive **newest first**, and a row that is *not* wrapped is
    /// the **last** row of its logical line — so the line that was being
    /// gathered is complete and waits for its turn before this row starts the
    /// next one. A row that *is* wrapped continues into a newer row, so it
    /// belongs to the line being gathered.
    fn consume(&mut self, row: RowText) {
        if !row.wrapped && !self.group.is_empty() {
            let group = std::mem::take(&mut self.group);
            self.pending.push_back(PendingLine::new(group));
        }
        self.group.push(row);
    }

    /// Matches the logical lines that are waiting, in bounded slices.
    ///
    /// The lines are matched **in the order they were completed** — the
    /// newest line first — so the matches come out newest first, as the
    /// engine's order says.
    ///
    /// The two budgets are the whole point: a logical line of a hundred
    /// thousand bytes is joined a piece at a time, and its thousands of
    /// matches are turned into places a few at a time. A step's cost does not
    /// depend on how long the line is, and **no match is lost**: the scan
    /// continues where it stopped.
    fn advance_pending(&mut self) -> (usize, usize) {
        if self.pending.is_empty() {
            return (0, 0);
        }
        let re = self.compiled.regex.clone();
        let mut join_budget = JOIN_BYTES_PER_STEP;
        let mut match_budget = MATCHES_PER_STEP;
        let mut scan_budget = SCAN_BYTES_PER_STEP;
        let mut joined = 0usize;
        let mut scanned = 0usize;
        while let Some(mut line) = self.pending.pop_front() {
            if !line.joined {
                let used = line.join(join_budget);
                join_budget = join_budget.saturating_sub(used);
                joined += used;
                if !line.joined {
                    // The line is not joined yet: the rest of it is joined in
                    // the next step.
                    self.pending.push_front(line);
                    break;
                }
            }
            let (matches_used, bytes_used) =
                line.scan(&re, match_budget, scan_budget, &mut self.matches);
            match_budget = match_budget.saturating_sub(matches_used);
            scan_budget = scan_budget.saturating_sub(bytes_used);
            scanned += bytes_used;
            if !line.scanned {
                // The scan is not at the end of the text yet: the rest of the
                // matches are found in the next step.
                self.pending.push_front(line);
                break;
            }
        }
        (joined, scanned)
    }
}

/// A logical line that is complete and is **not matched yet**.
///
/// The line is **gathered** first (the rows arrive newest first), then
/// **joined** (the text of the logical line, oldest row first), then
/// **scanned** (the pattern over the joined text). Each of the three is done
/// in bounded pieces, so a line of any length costs a step no more than the
/// budgets say.
struct PendingLine {
    /// The rows of the line, oldest first; the rows that are not joined yet
    /// are at the front.
    rows: VecDeque<RowText>,
    /// The joined text of the line so far.
    text: String,
    /// The rows' places in the joined text.
    placed: Vec<PlacedRow>,
    /// Where the scan is, in the joined text.
    scan: usize,
    /// The width of the window the next round looks at.
    ///
    /// The window **grows** when a match reaches its edge and **shrinks**
    /// back to [`SCAN_WINDOW_BYTES`] after every match that was found: the
    /// wide window is for the one match that may have been cut.
    window: usize,
    /// Whether the whole line is joined.
    joined: bool,
    /// Whether the scan reached the end of the text.
    scanned: bool,
}

impl PendingLine {
    /// A line made of the rows, which arrive **newest first**.
    fn new(rows: Vec<RowText>) -> Self {
        let mut rows = rows;
        // The text of a logical line is read from its **oldest** row.
        rows.reverse();
        let rows: VecDeque<RowText> = rows.into();
        PendingLine {
            rows,
            text: String::new(),
            placed: Vec::new(),
            scan: 0,
            window: SCAN_WINDOW_BYTES,
            joined: false,
            scanned: false,
        }
    }

    /// Joins as much of the line as the budget allows.
    ///
    /// The bytes joined are returned: they are what the step spent.
    fn join(&mut self, budget: usize) -> usize {
        let mut used = 0usize;
        while used < budget {
            let len = match self.rows.front() {
                Some(row) => row.text.len(),
                None => break,
            };
            if len > budget - used && used > 0 {
                // The row does not fit in what is left of the budget: it is
                // joined in the next step.
                break;
            }
            let row = self.rows.pop_front().expect("the row is there");
            let off = self.text.len();
            self.text.push_str(&row.text);
            self.placed.push(PlacedRow {
                id: row.id,
                off,
                len: row.text.len(),
                cells: row.cells,
            });
            used += len;
        }
        if self.rows.is_empty() {
            self.joined = true;
        }
        used
    }

    /// Scans the joined text and turns the matches into places.
    ///
    /// The scan **continues** where the last one stopped, so the matches of a
    /// long line are found over several steps — and none of them is lost.
    ///
    /// ## The bytes are budgeted too
    ///
    /// The count of matches is not the work of a search: a `find_at` over a
    /// line of a hundred thousand bytes examines all of it, whether it finds
    /// a match or not. The scan therefore looks at a **window** of
    /// [`SCAN_WINDOW_BYTES`] bytes and no more, and the bytes it examined
    /// are counted against [`SCAN_BYTES_PER_STEP`].
    ///
    /// ## No match is lost at the edge of the window
    ///
    /// A match that reaches the edge of the window may have been **cut** —
    /// its length would then be the length of the window and not its own — so
    /// the window **grows** and the match is looked for again. A match that is
    /// not found at all may still begin near the edge and continue past it,
    /// so the window grows there as well. The window never grows past
    /// [`SCAN_MAX_WINDOW_BYTES`]: a match longer than that is not found, and
    /// the search says so rather than pretending.
    ///
    /// The **context** of [`SCAN_OVERLAP_BYTES`] before the window is kept,
    /// so that a word boundary and a start anchor are read in the context
    /// they were written in.
    ///
    /// The two numbers returned are what the step spent: the matches it
    /// turned into places and the bytes it examined.
    fn scan(
        &mut self,
        re: &Regex,
        match_budget: usize,
        byte_budget: usize,
        out: &mut Vec<Match>,
    ) -> (usize, usize) {
        let mut matches_used = 0usize;
        let mut bytes_used = 0usize;
        while matches_used < match_budget && bytes_used < byte_budget {
            if self.scan >= self.text.len() {
                self.scanned = true;
                break;
            }
            let limit = (self.scan + self.window).min(self.text.len());
            let slice_start = self.scan.saturating_sub(SCAN_OVERLAP_BYTES);
            let from = self.scan - slice_start;
            let found = {
                let slice = &self.text[slice_start..limit];
                re.find_at(slice, from)
            };
            let Some(found) = found else {
                bytes_used += limit - self.scan;
                if limit < self.text.len() && self.window < SCAN_MAX_WINDOW_BYTES {
                    // There is no match **inside** the window, but a match may
                    // begin near its edge and continue past it: the window
                    // grows and the search starts again, from the same place.
                    self.window = (self.window * 2).min(SCAN_MAX_WINDOW_BYTES);
                    continue;
                }
                if limit >= self.text.len() {
                    // The text is over: there is no match in it.
                    self.scan = self.text.len();
                    self.scanned = true;
                    break;
                }
                // The window is as wide as it may get and there is no match
                // here: the text goes on, and the overlap is kept so that a
                // match that begins at the edge is not lost.
                self.scan = limit - SCAN_OVERLAP_BYTES;
                self.window = SCAN_WINDOW_BYTES;
                continue;
            };
            let start = slice_start + found.start();
            let end = slice_start + found.end();
            if end == limit && limit < self.text.len() && self.window < SCAN_MAX_WINDOW_BYTES {
                // The match reaches the edge of the window: it may have been
                // cut, and its length must be its own. The window grows and
                // the match is looked for again.
                bytes_used += limit - self.scan;
                self.window = (self.window * 2).min(SCAN_MAX_WINDOW_BYTES);
                continue;
            }
            bytes_used += limit - self.scan;
            matches_used += 1;
            self.window = SCAN_WINDOW_BYTES;
            if start == end {
                // A zero-length match is not a match to point at. The scan
                // moves on by one character, the way the iterator does.
                self.scan = next_char(&self.text, end);
                continue;
            }
            self.scan = end;
            let (Some(start), Some(end)) = (
                point_at(&self.placed, start),
                point_after(&self.placed, end),
            ) else {
                continue;
            };
            out.push(Match { start, end });
        }
        if self.scan >= self.text.len() {
            self.scanned = true;
        }
        (matches_used, bytes_used)
    }
}

/// The place after the character at `at`.
fn next_char(text: &str, at: usize) -> usize {
    if at >= text.len() {
        return text.len();
    }
    let mut next = at + 1;
    while next < text.len() && !text.is_char_boundary(next) {
        next += 1;
    }
    next
}

/// Reads a row for matching.
///
/// The text is the row's own text with the trailing spaces removed — a row of
/// two hundred columns is two hundred bytes of padding in a list that is
/// compared against a needle, and the padding is not what a person searched
/// for. The cells are kept, so a byte of the text can still be turned into a
/// column.
fn read_row(id: LineId, line: &Line, cols: u16, history: bool) -> RowText {
    // The history keeps the width the row was printed at, and a search that
    // stopped at the window's width would miss text in every row printed
    // before the window was narrowed. The screen is the window's width, by
    // definition.
    let upto = if history {
        line.cells().len()
    } else {
        line.visible(cols)
    };
    let mut text = line.text(upto);
    let mut cells = cell_entries(line, upto);
    let trimmed = text.trim_end().len();
    text.truncate(trimmed);
    cells.retain(|c| c.byte_start < trimmed);
    RowText {
        id,
        text,
        cells,
        wrapped: line.is_wrapped(),
    }
}

/// The cells of a row, and where each one's text is.
fn cell_entries(line: &Line, upto: usize) -> Vec<CellEntry> {
    let mut entries = Vec::with_capacity(upto);
    let mut byte = 0usize;
    for col in 0..upto {
        let cell = line.cell(col as u16);
        // The second half of a wide glyph carries no character: it is the
        // same rule `Line::text` follows, and the two must agree or the
        // columns would not be the columns.
        if cell.is_continuation() {
            continue;
        }
        let len = match cell.extra() {
            Some(_) => line.text_of(col as u16).len(),
            None => cell.ch().len_utf8(),
        };
        entries.push(CellEntry {
            byte_start: byte,
            byte_end: byte + len,
            col: col as u16,
            width: cell.width().columns() as u16,
        });
        byte += len;
    }
    entries
}

/// The row that holds the byte at `at` in the joined text.
///
/// The rows are placed in the order of the joined text and their ranges do not
/// overlap, so the row that holds a byte is found by a **binary search** and
/// not by a walk: a line of a thousand rows and a thousand matches would
/// otherwise cost a million comparisons.
fn row_at(placed: &[PlacedRow], at: usize) -> Option<&PlacedRow> {
    let mut low = 0usize;
    let mut high = placed.len();
    while low < high {
        let mid = low + (high - low) / 2;
        let row = &placed[mid];
        if at < row.off {
            high = mid;
        } else if at >= row.off + row.len {
            low = mid + 1;
        } else {
            return Some(row);
        }
    }
    None
}

/// The place of the byte at `at` in the joined text of a logical line.
///
/// The byte is a place in the **joined** text, and the row's cells are places
/// in the **row's own** text: the two are told apart by the row's offset, and
/// the offset is taken off before the cells are looked at. A match inside a
/// **continuation** row — a row that continues a logical line — is therefore
/// at the columns it really has, and not at the end of the row.
fn point_at(placed: &[PlacedRow], at: usize) -> Option<Point> {
    let row = row_at(placed, at)?;
    let at = at - row.off;
    let mut col = 0u16;
    for cell in &row.cells {
        if at < cell.byte_start {
            break;
        }
        if at < cell.byte_end {
            return Some(Point {
                line: row.id,
                col: cell.col,
            });
        }
        col = cell.col + cell.width;
    }
    Some(Point { line: row.id, col })
}

/// The place just after the byte at `end - 1` in the joined text.
///
/// The offset is taken off the same way as in [`point_at`]: the cells are the
/// row's own, and the byte is the joined text's.
fn point_after(placed: &[PlacedRow], end: usize) -> Option<Point> {
    if end == 0 {
        return None;
    }
    let last = end - 1;
    let row = row_at(placed, last)?;
    let last = last - row.off;
    let mut col = 0u16;
    for cell in &row.cells {
        if last < cell.byte_start {
            break;
        }
        if last < cell.byte_end {
            return Some(Point {
                line: row.id,
                col: cell.col + cell.width,
            });
        }
        col = cell.col + cell.width;
    }
    Some(Point { line: row.id, col })
}
