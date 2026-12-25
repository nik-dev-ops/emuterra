//! ## What this is
//!
//! A **pure state machine** over the terminal's text: a cursor, a selection
//! and a pending key prefix. It moves a cursor, it grows a selection, it
//! answers "what should be copied" — and it **never touches the program**.
//!
//! ## Why the keys are vi's
//!
//! `h j k l` / the arrows, `w b e` / `W B E`, `0 ^ $`, `H M L`, `gg G`,
//! `Ctrl+u Ctrl+d Ctrl+b Ctrl+f`, `v V Ctrl+v`, `y`, `/ ? n N` and `q` /
//! `Esc`.
//!
//! `p P d x`. The reason is the buffer's nature and not a taste: the history
//! is **read-only**, so "delete in copy mode" deletes nothing, and "paste
//! before the cursor" in a read-only buffer is a paste into the **shell**,
//! which `Ctrl+Shift+V` already is.
//!
//! `H` is the **top of the screen**, `L` the **bottom** and `M` the middle.
//!
//! ## The buffer, and what `gg` and `G` mean
//!
//! The machine walks **one buffer**: the grid's **history** (oldest first)
//! and then its **screen** (top row first), which is the order the grid
//! itself numbers its lines in (`Grid::line_id_of`). The buffer's last line
//! is therefore the **bottom row of the screen**.
//!
//! `gg` goes to the **oldest** line the terminal still has and `G` to the
//! **newest** — vi's "first and last line of the file", with the file being
//! everything the terminal has shown. The trailing **blank** rows of the
//! screen are rows of the terminal and are part of the buffer, so `G` may
//! land on one; the horizontal motions stop at the row's **last character**,
//! so the cursor never sits in the padding.
//!
//! ## The selection is the **selection model's** selection
//!
//! | the key | the mode | what it covers |
//! |---------|----------|---------------|
//! | `v` | `Stream` | a run of text (vi's character-wise) |
//! | `V` | `Line` | whole rows (vi's line-wise) |
//! | `Ctrl+v` | `Block` | a rectangle (vi's block-wise) |
//!
//! A selection **starts** at the cursor (`v`, `V` and `Ctrl+v` all begin one
//! at the cursor) and the **anchor stays put** while the cursor moves, so the
//! selection is the two places the model already holds — **not** a third
//! representation of the same thing.
//!
//! **A selection whose rows were re-laid is dropped, not moved**: the model's
//! `is_valid_for` answers that, and the machine obeys it.
//!
//! ## The words
//!
//! Two word kinds, as in vi:
//!
//! * a **small word** (`w b e`) is a run of letters, digits and `_`;
//! * a **big word** (`W B E`) is a run of anything that is not whitespace.
//!
//! Punctuation is a **separator** for the small word and part of the big one,
//! which is vi's rule and the reason `w` and `W` differ on `root@host:/log`.
//!
//! The three motions are pinned so a reader does not have to guess:
//!
//! * `w` — vi's rule: a cursor **strictly inside** a word goes to that
//!   word's **end**, a cursor on a word's **first** character goes to the
//!   **start of the next** word, and a cursor on **no** word goes to the
//!   start of the next word;
//! * `b` — the **start of the word the cursor is in**, and the start of the
//!   word before it when the cursor is on a word's first character or on no
//!   word at all;
//! * `e` — the **end of the word the cursor is in**, the end of the next
//!   word when the cursor is on no word at all, and the end of the word
//!   *after* that when the cursor is already at its word's end.
//!
//! ## What this module does **not** do
//!
//! * It does **not** scroll the view. The window's view follows the cursor,
//!   so `zz` — "centre the current line" — is **not** a key here: the line is
//!   centred by being followed.
//! * It does **not** search. `/ ? n N` answer [`CopyEffect::Search`] and the
//!   window drives the search engine with them.
//! * It does **not** write to the terminal, and it does **not** read a
//!   setting: the keys are **vi's vocabulary**, and the one key that is the
//!   **window's** — the chord that enters the mode — is a setting of the
//!   window's own.
//!
//! ## One caveat the machine shares with the selection model
//!
//! The cursor's line is named by its **stable id**, and the ids of the
//! **screen's** rows move when the screen scrolls (a screen row's id is
//! `dropped + its index`, and the history's length is part of that index).
//! The **history's** ids do not move. This is the selection model's own
//! property — "the screen's rows are live" — and the machine inherits it
//! rather than inventing a second addressing scheme.

use emuterra_termcore::selection::{Point, Selection, SelectionMode};
use emuterra_termcore::Grid;

/// Which way a search goes.
///
/// The four answers are the four keys the search has: `/` and `?` **start**
/// a search and `n` and `N` **move among** its matches. `n` and `N` are
/// relative to the search that is running, so the **window** — which owns
/// that search — is the one that knows which way it goes; the machine only
/// says which of the two keys was pressed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Direction {
    /// A search forwards — towards the **newer** text (`/`).
    Forward,
    /// A search backwards — towards the **older** text (`?`).
    Backward,
    /// The **next** match (`n`).
    Next,
    /// The **previous** match (`N`).
    Previous,
}

/// A key, as the copy mode sees it.
///
/// The window builds one of these from the platform's key event (see
/// [`CopyKey::from_terminal_key`]) and hands it to [`CopyMode::key`]. The
/// machine never sees a `winit` event, so every rule in it is testable
/// without a display server.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CopyKey {
    /// A printable character.
    Char(char),
    /// A character with **Ctrl** held (`Ctrl+u`, `Ctrl+v`, …).
    Ctrl(char),
    /// The left arrow.
    Left,
    /// The right arrow.
    Right,
    /// The up arrow.
    Up,
    /// The down arrow.
    Down,
    /// The escape key.
    Esc,
}

impl CopyKey {
    /// The copy-mode key for a terminal key, or `None` for a key the mode
    /// does not answer.
    ///
    /// **Alt is never a copy-mode key**: the mode has no Alt vocabulary, and
    /// a key that arrives with Alt held is a key the person pressed on
    /// purpose for something else.
    ///
    /// **Shift is not a copy-mode key either**, and the reason is the
    /// window's: `Ctrl+Shift+V` is **Paste**, so the window decides which
    /// keys reach the machine and this function only translates the ones
    /// that do.
    pub fn from_terminal_key(key: &emuterra_termcore::Key) -> Option<CopyKey> {
        use emuterra_termcore::KeyCode;
        if key.alt {
            return None;
        }
        match key.code {
            KeyCode::Char(c) => {
                if key.ctrl {
                    Some(CopyKey::Ctrl(c))
                } else {
                    Some(CopyKey::Char(c))
                }
            }
            KeyCode::Left => Some(CopyKey::Left),
            KeyCode::Right => Some(CopyKey::Right),
            KeyCode::Up => Some(CopyKey::Up),
            KeyCode::Down => Some(CopyKey::Down),
            KeyCode::Escape => Some(CopyKey::Esc),
            _ => None,
        }
    }
}

/// What a key did.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum CopyEffect {
    /// The cursor moved. Nothing is selected.
    Moved,
    /// The **selection** changed: it started, or it grew with the cursor.
    Selected,
    /// The text to put on the clipboard, and **copy mode ends here**.
    ///
    /// The effect carries the text and the end of the mode together,
    /// because "yank and stay" is not what `y` does in this program: the
    /// copy is the point of the mode, and `q` is the way out for a person who
    /// did **not** want to copy.
    Yank(String),
    /// A search was asked for.
    Search(Direction),
    /// Copy mode ends, and **nothing is copied**.
    Leave,
    /// The key does nothing here.
    Ignored,
}

/// One row of the copy-mode key table.
///
/// The table is a **`const`** so the help window can list it without a
/// second list of the same keys somewhere else.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CopyModeKey {
    /// The keys, written as they are in the guide.
    pub keys: &'static str,
    /// The **catalogue key** of what they do.
    ///
    /// A key and not the sentence itself, because the sentence is what a
    /// person reads and a sentence in a `.rs` file is a sentence no
    /// translator can reach. The help window reads it with `tr!`, and the
    /// catalogue holds the words in both languages.
    pub action: &'static str,
}

/// The copy-mode keys, as the help window lists them.
///
/// Every key here is **answered** by [`CopyMode::key`]; the keys the mode
/// does not answer (`p P d x`, `zz`) are **not** in this table, because a
/// table that lists a key nothing answers is a table that lies.
///
/// The `action` of every row is a **catalogue key** — the sentence itself
/// lives in `assets/i18n/<language>.ftl` and is read with `tr!`.
pub const COPY_MODE_KEYS: &[CopyModeKey] = &[
    CopyModeKey {
        keys: "h j k l",
        action: "copy-mode.move-char",
    },
    CopyModeKey {
        keys: "w b e",
        action: "copy-mode.move-word",
    },
    CopyModeKey {
        keys: "W B E",
        action: "copy-mode.move-word-big",
    },
    CopyModeKey {
        keys: "0 ^ $",
        action: "copy-mode.line-start",
    },
    CopyModeKey {
        keys: "H M L",
        action: "copy-mode.screen",
    },
    CopyModeKey {
        keys: "g g",
        action: "copy-mode.buffer-start",
    },
    CopyModeKey {
        keys: "G",
        action: "copy-mode.buffer-end",
    },
    CopyModeKey {
        keys: "Ctrl+u Ctrl+d",
        action: "copy-mode.half-page",
    },
    CopyModeKey {
        keys: "Ctrl+b Ctrl+f",
        action: "copy-mode.page",
    },
    CopyModeKey {
        keys: "v",
        action: "copy-mode.select-stream",
    },
    CopyModeKey {
        keys: "V",
        action: "copy-mode.select-line",
    },
    CopyModeKey {
        keys: "Ctrl+v",
        action: "copy-mode.select-block",
    },
    CopyModeKey {
        keys: "y",
        action: "copy-mode.yank",
    },
    CopyModeKey {
        keys: "/ ?",
        action: "copy-mode.search",
    },
    CopyModeKey {
        keys: "n N",
        action: "copy-mode.match",
    },
    CopyModeKey {
        keys: "q Esc",
        action: "copy-mode.leave",
    },
];

/// The copy-mode machine.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CopyMode {
    /// Where the cursor is.
    pub cursor: Point,
    /// The selection, when there is one.
    ///
    /// It is the **selection model's** selection, so the text that comes out
    /// of it is the text the mouse would copy.
    pub selection: Option<Selection>,
    /// A key prefix that is waiting for its second key.
    ///
    /// Only `g` uses it: `gg` is two keys and `G` is one.
    pub pending: Option<char>,
}

impl CopyMode {
    /// A copy mode whose cursor is on the **newest** line of the buffer, at
    /// its first column.
    pub fn new(grid: &Grid) -> Self {
        let index = CopyMode::last_content_index(grid);
        CopyMode {
            cursor: Point::new(grid.line_id_of(index), 0),
            selection: None,
            pending: None,
        }
    }

    /// The buffer's length: the history and the screen.
    fn buffer_len(grid: &Grid) -> usize {
        grid.scrollback_len() + grid.rows() as usize
    }

    /// The index of the buffer's last line that **holds text**.
    ///
    /// The screen's trailing blank rows are rows of the terminal, but they
    /// are not the end of the output: a person who asks for the end wants
    /// the last line the program printed, and a cursor on an empty row is a
    /// cursor with nothing under it.
    ///
    /// A screen with **no** text at all — a program that cleared it —
    /// answers the **history's** last line, which is the last line the
    /// terminal scrolled off. A terminal with no history either answers its
    /// first line: the mode still has a place to be.
    fn last_content_index(grid: &Grid) -> usize {
        let history = grid.scrollback_len();
        for row in (0..grid.rows() as usize).rev() {
            let id = grid.line_id_of(history + row);
            let Some(line) = grid.line(id) else {
                continue;
            };
            if line.cells().iter().any(|cell| cell.ch() != ' ') {
                return history + row;
            }
        }
        history.saturating_sub(1)
    }

    /// The characters of the buffer's line at `index`, with the column each
    /// one is at.
    ///
    /// A **wide** character is one character in two cells, and the second
    /// cell is a continuation, not a character — it is skipped here, so the
    /// list is characters and not cells.
    fn row_chars(grid: &Grid, index: usize) -> Vec<(char, u16)> {
        let Some(line) = grid.line(grid.line_id_of(index)) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (col, cell) in line.cells().iter().enumerate() {
            if cell.width().is_continuation() {
                continue;
            }
            out.push((cell.ch(), col as u16));
        }
        out
    }

    /// The column of the line's **first** character, or `0` for a blank row.
    fn first_char_col(grid: &Grid, index: usize) -> u16 {
        CopyMode::row_chars(grid, index)
            .into_iter()
            .find(|(ch, _)| *ch != ' ')
            .map(|(_, col)| col)
            .unwrap_or(0)
    }

    /// The column of the line's **last** character, or `0` for a blank row.
    ///
    /// The horizontal motions stop here, so the cursor never sits in the
    /// padding of a row — which is what `$` means in vi.
    fn last_char_col(grid: &Grid, index: usize) -> u16 {
        CopyMode::row_chars(grid, index)
            .into_iter()
            .rev()
            .find(|(ch, _)| *ch != ' ')
            .map(|(_, col)| col)
            .unwrap_or(0)
    }

    /// Whether a character is part of a **small word**.
    fn is_small_word_char(ch: char) -> bool {
        ch.is_alphanumeric() || ch == '_'
    }

    /// Whether a character is part of a **big word**.
    fn is_big_word_char(ch: char) -> bool {
        !ch.is_whitespace()
    }

    /// Whether a character is part of a word of the given kind.
    fn is_word_char(ch: char, big: bool) -> bool {
        if big {
            CopyMode::is_big_word_char(ch)
        } else {
            CopyMode::is_small_word_char(ch)
        }
    }

    /// The words of the buffer's line at `index`, as `(first column, last
    /// column)` pairs.
    ///
    /// A run of word characters is **one** word, and the pairs are in the
    /// row's order.
    fn words(grid: &Grid, index: usize, big: bool) -> Vec<Word> {
        let chars = CopyMode::row_chars(grid, index);
        let mut out: Vec<Word> = Vec::new();
        let mut k = 0;
        while k < chars.len() {
            if !CopyMode::is_word_char(chars[k].0, big) {
                k += 1;
                continue;
            }
            let start = chars[k].1;
            let mut last = start;
            while k + 1 < chars.len() && CopyMode::is_word_char(chars[k + 1].0, big) {
                k += 1;
                last = chars[k].1;
            }
            out.push((start, last));
            k += 1;
        }
        out
    }

    /// The word the cursor is **in**, and the word before it.
    ///
    /// The first is the word whose run of characters covers the column, and
    /// the second is the last word of the row that ends before it.
    fn word_at(grid: &Grid, index: usize, col: u16, big: bool) -> (Option<Word>, Option<Word>) {
        let words = CopyMode::words(grid, index, big);
        let current = words
            .iter()
            .find(|(start, end)| *start <= col && col <= *end)
            .copied();
        let before = words.iter().rev().find(|(_, end)| *end < col).copied();
        (current, before)
    }

    /// The start of the next word: vi's `w`.
    ///
    /// vi's rule, which is not "the next word's start":
    ///
    /// * a cursor **strictly inside** a word goes to the **end** of that
    ///   word — which is why `dw` in the middle of a word leaves its last
    ///   character;
    /// * a cursor on a word's **first** character goes to the **start of the
    ///   next** word;
    /// * a cursor on **no** word goes to the start of the next word.
    fn word_forward(grid: &Grid, index: usize, col: u16, big: bool) -> Option<(usize, u16)> {
        let words = CopyMode::words(grid, index, big);
        let current = words
            .iter()
            .find(|(start, end)| *start <= col && col <= *end)
            .copied();
        if let Some((start, end)) = current {
            // Strictly inside the word: its **end**.
            if col > start {
                return Some((index, end));
            }
        }
        // The start of the next word, on this row or on the rows below. The
        // cursor's own word is skipped by the `start > col` test.
        if let Some((start, _)) = words.iter().find(|(start, _)| *start > col) {
            return Some((index, *start));
        }
        for row in index + 1..CopyMode::buffer_len(grid) {
            if let Some((start, _)) = CopyMode::words(grid, row, big).first() {
                return Some((row, *start));
            }
        }
        None
    }

    /// The start of the previous word: vi's `b`.
    ///
    /// A cursor **inside** a word goes to that word's start, and a cursor
    /// on a word's first character goes to the **previous** word's start.
    fn word_backward(grid: &Grid, index: usize, col: u16, big: bool) -> Option<(usize, u16)> {
        let (current, before) = CopyMode::word_at(grid, index, col, big);
        if let Some((start, _)) = current {
            // Inside the word: its own start.
            if col > start {
                return Some((index, start));
            }
            // On its first character: the word **before** it.
            if let Some((start, _)) = before {
                return Some((index, start));
            }
        } else if let Some((start, _)) = before {
            // On no word at all: the last word before the cursor.
            return Some((index, start));
        }
        // The rows above: the last word of the first row that has one.
        let mut row = index;
        while let Some(above) = row.checked_sub(1) {
            if let Some((start, _)) = CopyMode::words(grid, above, big).last() {
                return Some((above, *start));
            }
            row = above;
        }
        None
    }

    /// The end of a word: vi's `e`.
    ///
    /// The end of the word the cursor is **in**, the end of the next word
    /// when the cursor is on no word at all, and — when the cursor already
    /// **is** at the end of its word — the end of the word after that.
    fn word_end(grid: &Grid, index: usize, col: u16, big: bool) -> Option<(usize, u16)> {
        let words = CopyMode::words(grid, index, big);
        let current = words
            .iter()
            .find(|(start, end)| *start <= col && col <= *end)
            .copied();
        if let Some((_, end)) = current {
            if col < end {
                return Some((index, end));
            }
        }
        // The end of the next word, on this row or on the rows below.
        for (start, end) in words.iter() {
            if *start > col {
                return Some((index, *end));
            }
        }
        for row in index + 1..CopyMode::buffer_len(grid) {
            if let Some((_, end)) = CopyMode::words(grid, row, big).first() {
                return Some((row, *end));
            }
        }
        None
    }

    /// The cursor's buffer index, or the last line of the buffer when the
    /// cursor's line is gone.
    fn cursor_index(&self, grid: &Grid) -> usize {
        let first = grid.first_line_id().0;
        match self.cursor.line.0.checked_sub(first) {
            Some(relative) => {
                let index = relative as usize;
                if index < CopyMode::buffer_len(grid) {
                    index
                } else {
                    CopyMode::buffer_len(grid).saturating_sub(1)
                }
            }
            None => CopyMode::buffer_len(grid).saturating_sub(1),
        }
    }

    /// Moves the cursor to a place and keeps the selection in step.
    ///
    /// The selection's **anchor** stays where it was made and its **head**
    /// follows the cursor — so a selection is the model's two places and
    /// not a third copy of them.
    fn move_to(&mut self, grid: &Grid, index: usize, col: u16) -> CopyEffect {
        let index = index.min(CopyMode::buffer_len(grid).saturating_sub(1));
        let id = grid.line_id_of(index);
        let col = col.min(CopyMode::last_char_col(grid, index));
        if self.cursor == Point::new(id, col) {
            return CopyEffect::Ignored;
        }
        self.cursor = Point::new(id, col);
        if let Some(selection) = self.selection.as_mut() {
            if !selection.is_valid_for(grid) {
                // The rows were re-laid: the selection is **dropped**, not
                // moved onto text that took its place.
                self.selection = None;
                return CopyEffect::Moved;
            }
            selection.extend_to(self.cursor);
            return CopyEffect::Selected;
        }
        CopyEffect::Moved
    }

    /// Puts the cursor on a **place** — the search's match, say.
    ///
    /// ## Why the window needs a door
    ///
    /// The machine moves the cursor by **index** and **column**, and the
    /// window's search names a match by its **stable id**. This is the
    /// bridge between the two, and it is a method and not a field write so
    /// that the **selection** is kept in step the way every other motion
    /// keeps it in step.
    ///
    /// A place whose line is **gone** is refused: the machine does not move
    /// to other text, and a cursor on a line that was trimmed would be a
    /// cursor on somebody else's characters.
    pub fn place_cursor(&mut self, grid: &Grid, point: Point) {
        let first = grid.first_line_id().0;
        let Some(relative) = point.line.0.checked_sub(first) else {
            return;
        };
        let index = relative as usize;
        if index >= CopyMode::buffer_len(grid) {
            return;
        }
        self.move_to(grid, index, point.col);
    }

    /// Starts a selection at the cursor.
    fn start_selection(&mut self, grid: &Grid, mode: SelectionMode) -> CopyEffect {
        self.selection = Some(Selection::of(grid, self.cursor, self.cursor, mode));
        CopyEffect::Selected
    }

    /// Answers a key.
    ///
    /// `rows` is the number of rows the pane shows: it is the **page**, and
    /// the half page is half of it.
    pub fn key(&mut self, grid: &Grid, key: CopyKey, rows: u16) -> CopyEffect {
        // A pending `g` is answered by the **second** key only. Any other
        // key abandons the prefix and is answered on its own — vi's rule, and
        // the reason a mistyped `g` does not eat the next key.
        if let Some(prefix) = self.pending.take() {
            if prefix == 'g' {
                match key {
                    CopyKey::Char('g') => return self.go_to(grid, 0),
                    other => return self.key(grid, other, rows),
                }
            }
        }
        match key {
            CopyKey::Esc => CopyEffect::Leave,
            CopyKey::Char('q') => CopyEffect::Leave,

            CopyKey::Char('g') => {
                self.pending = Some('g');
                CopyEffect::Ignored
            }
            CopyKey::Char('G') => {
                let last = CopyMode::last_content_index(grid);
                self.go_to(grid, last)
            }

            CopyKey::Char('h') | CopyKey::Left => {
                let index = self.cursor_index(grid);
                let col = self.cursor.col;
                self.move_to(grid, index, col.saturating_sub(1))
            }
            CopyKey::Char('l') | CopyKey::Right => {
                let index = self.cursor_index(grid);
                let col = self.cursor.col;
                self.move_to(grid, index, col + 1)
            }
            CopyKey::Char('j') | CopyKey::Down => {
                let index = self.cursor_index(grid);
                let col = self.cursor.col;
                self.move_to(grid, index + 1, col)
            }
            CopyKey::Char('k') | CopyKey::Up => {
                let index = self.cursor_index(grid);
                let col = self.cursor.col;
                self.move_to(grid, index.saturating_sub(1), col)
            }

            CopyKey::Char('0') => {
                let index = self.cursor_index(grid);
                self.move_to(grid, index, 0)
            }
            CopyKey::Char('^') => {
                let index = self.cursor_index(grid);
                let col = CopyMode::first_char_col(grid, index);
                self.move_to(grid, index, col)
            }
            CopyKey::Char('$') => {
                let index = self.cursor_index(grid);
                let col = CopyMode::last_char_col(grid, index);
                self.move_to(grid, index, col)
            }

            CopyKey::Char('w') => self.word_motion(grid, false, WordMotion::Forward),
            CopyKey::Char('W') => self.word_motion(grid, true, WordMotion::Forward),
            CopyKey::Char('b') => self.word_motion(grid, false, WordMotion::Backward),
            CopyKey::Char('B') => self.word_motion(grid, true, WordMotion::Backward),
            CopyKey::Char('e') => self.word_motion(grid, false, WordMotion::End),
            CopyKey::Char('E') => self.word_motion(grid, true, WordMotion::End),

            CopyKey::Char('H') => {
                let index = CopyMode::screen_top_index(grid);
                self.go_to(grid, index)
            }
            CopyKey::Char('M') => {
                let index = CopyMode::screen_middle_index(grid, rows);
                self.go_to(grid, index)
            }
            CopyKey::Char('L') => {
                let index = CopyMode::screen_bottom_index(grid, rows);
                self.go_to(grid, index)
            }

            CopyKey::Ctrl('u') => {
                let index = self.cursor_index(grid);
                let half = (rows / 2).max(1) as usize;
                self.go_to(grid, index.saturating_sub(half))
            }
            CopyKey::Ctrl('d') => {
                let index = self.cursor_index(grid);
                let half = (rows / 2).max(1) as usize;
                self.go_to(grid, index.saturating_add(half))
            }
            CopyKey::Ctrl('b') => {
                let index = self.cursor_index(grid);
                self.go_to(grid, index.saturating_sub(rows.max(1) as usize))
            }
            CopyKey::Ctrl('f') => {
                let index = self.cursor_index(grid);
                self.go_to(grid, index.saturating_add(rows.max(1) as usize))
            }

            CopyKey::Char('v') => self.start_selection(grid, SelectionMode::Stream),
            CopyKey::Char('V') => self.start_selection(grid, SelectionMode::Line),
            CopyKey::Ctrl('v') => self.start_selection(grid, SelectionMode::Block),

            CopyKey::Char('y') => self.yank(grid),

            CopyKey::Char('/') => CopyEffect::Search(Direction::Forward),
            CopyKey::Char('?') => CopyEffect::Search(Direction::Backward),
            CopyKey::Char('n') => CopyEffect::Search(Direction::Next),
            CopyKey::Char('N') => CopyEffect::Search(Direction::Previous),

            // The keys the mode **drops** (`p P d x`), and every key the mode
            // does not answer: `Ignored`, and **nothing else happens**.
            _ => CopyEffect::Ignored,
        }
    }

    /// Moves the cursor to a buffer index, keeping the column where it can.
    fn go_to(&mut self, grid: &Grid, index: usize) -> CopyEffect {
        let col = self.cursor.col;
        self.move_to(grid, index, col)
    }

    /// The **first visible line** of the screen.
    ///
    /// The screen is the grid's own rows, and the view may be **scrolled
    /// back**: the visible window then starts in the history,
    /// `viewport_top` lines above the screen's first row. `H` is that
    /// line, so `H` means "the top of what I am looking at" — vi's meaning
    /// and not "the top of the live screen", which is a different line when
    /// the reader has scrolled.
    fn screen_top_index(grid: &Grid) -> usize {
        let history = grid.scrollback_len();
        let back = grid.viewport_top().min(history);
        history - back
    }

    /// The **middle** visible line.
    fn screen_middle_index(grid: &Grid, rows: u16) -> usize {
        let top = CopyMode::screen_top_index(grid);
        top + (rows.saturating_sub(1) as usize) / 2
    }

    /// The **last** visible line.
    fn screen_bottom_index(grid: &Grid, rows: u16) -> usize {
        let top = CopyMode::screen_top_index(grid);
        let last = top + (rows.max(1) as usize) - 1;
        last.min(CopyMode::buffer_len(grid).saturating_sub(1))
    }

    /// A word motion.
    fn word_motion(&mut self, grid: &Grid, big: bool, motion: WordMotion) -> CopyEffect {
        let index = self.cursor_index(grid);
        let col = self.cursor.col;
        let found = match motion {
            WordMotion::Forward => CopyMode::word_forward(grid, index, col, big),
            WordMotion::Backward => CopyMode::word_backward(grid, index, col, big),
            WordMotion::End => CopyMode::word_end(grid, index, col, big),
        };
        match found {
            Some((row, c)) => self.move_to(grid, row, c),
            None => CopyEffect::Ignored,
        }
    }

    /// The yank: the selection's text, and the end of the mode.
    ///
    /// A selection that is **not valid** for the grid — its rows were
    /// re-laid — is **dropped** and nothing is copied: a yank of other text
    /// would be worse than no yank.
    fn yank(&mut self, grid: &Grid) -> CopyEffect {
        let Some(selection) = self.selection.take() else {
            // `y` with nothing selected copies nothing: there is no
            // operator-pending `y` in this mode.
            return CopyEffect::Ignored;
        };
        if !selection.is_valid_for(grid) {
            return CopyEffect::Ignored;
        }
        CopyEffect::Yank(selection.text(grid))
    }
}

/// A word: the columns of its **first** and its **last** character.
type Word = (u16, u16);

/// Which way a word motion goes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum WordMotion {
    /// The start of the next word (`w`).
    Forward,
    /// The start of the previous word (`b`).
    Backward,
    /// The end of a word (`e`).
    End,
}
