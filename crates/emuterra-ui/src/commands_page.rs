//! The **Commands page** — the pane's own history.
//!
//! ## What this is
//!
//! The **panel** that listed the commands of the active pane is a **page** now:
//! a **tab** in the strip, drawn over the terminal band, with the terminal
//! behind it still running.
//!
//! ## Where the commands come from
//!
//! From [`emuterra_termcore::Grid::commands`] — the **one** function that reads
//! the `OSC 133` marks. The window does not read the marks itself: a second
//! reader of the marks would be a second answer to "what did this pane run",
//! and the two would drift the moment a mark's rule changed.
//!
//! ## The model stays the model's
//!
//! [`CommandRow`] and [`command_rows`] are the **history's** own facts, and the
//! page **draws** them: the row is a projection of the command, and the page
//! holds no second copy of it.
//!
//! ## The cost of the list, and the bound
//!
//! [`Grid::commands`] walks the pane's whole history.
//!
//! **The bound is a constant and not a settings key**, and that is a decision:
//! there is deliberately no settings key for it: this
//! bound is a **cost**, not a preference — the same kind of thing as
//! `urls::MAX_URL_LEN`.
//!
//! ## What the page does **not** do
//!
//! It does not scroll the view and it does not touch the terminal: it says
//! **what** a row means and the window does it. A page that scrolled the view
//! itself would be a page a test could not exercise without a display server.

use emuterra_termcore::{Command, LineId};

/// The key of the page's **list**.
///
/// The list's own key, and the answer a list activation carries: a page with
/// two lists says which one was activated.
pub const LIST_KEY: &str = "commands";

/// The title of the page.
pub const TITLE: &str = "commands-dialog.title";

/// The most rows of history the page reads.
///
/// **The cost bound**, and the reason it is a number in this file rather than a
/// settings key is in the module's own header.
pub const MAX_HISTORY_ROWS: usize = 50_000;

/// What the page says when the pane has **no** commands.
///
/// ## Why it says how to get them
///
/// An empty list is a **question** ("why is there nothing here?"), and a page
/// that answers it with "nothing to choose from" leaves the person to guess.
/// The commands are there because the **shell integration** marks the
/// prompts; a shell that does not mark them marks nothing, and the sentence
/// says so.
pub const EMPTY_SENTENCE: &str = "commands-dialog.empty";

/// The **catalogue's keys** the page's own rows carry.
///
/// The **keys** and not the drawn words: a row's word is localised, and a
/// table that named the English spelling would find nothing the moment the
/// window spoke Serbian.
///
/// The **list** is the one place the keys are written, and the window's
/// parity table (`crates/emuterra-cli/tests/cli.rs`) reads them out of it —
/// the same way the Files page's controls are read out of its own lists.
pub const COMMANDS_ROW_KEYS: &[&str] = &[
    "commands-page.summary-one",
    "commands-page.summary-few",
    "commands-page.summary-many",
    "commands-page.detail",
];

/// The **counted** rows of the page's summary — *one*, *few* and *many*.
///
/// The count is counted the **catalogue's** way (`plural.rule`), so one
/// command is "1 command" and not "1 commands".
pub const SUMMARY_KEYS: [&str; 3] = [
    "commands-page.summary-one",
    "commands-page.summary-few",
    "commands-page.summary-many",
];

/// The key of the rows' **detail** — the status and the age.
pub const DETAIL_KEY: &str = "commands-page.detail";

/// The key of the sentence a command with **no text** shows as its label.
///
/// A command whose `B` mark was never seen has no text on the screen, and an
/// empty label would be a row that says nothing.
pub const NO_TEXT: &str = "commands-page.no-text";

/// One row of the list: a command, and the facts beside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandRow {
    /// The command's **text** — what was between the `B` and the `C` marks.
    pub text: String,
    /// The command's exit code when known; otherwise `None`.
    pub exit: Option<i32>,
    /// Whether a command with an unknown exit status has been superseded.
    pub finished: bool,
    /// How many lines ago the command's **prompt** was.
    pub age: usize,
    /// The **prompt's** line — where the view jumps to.
    ///
    /// The history's own fact, kept in the row: the grid's `Command` carries
    /// the prompt's **id**, and the id is what the jump scrolls to. The row
    /// carries it so the page holds **one** copy of the command and not two.
    pub prompt: LineId,
}

impl CommandRow {
    /// A row of a command.
    pub fn new(text: &str, exit: Option<i32>, age: usize, prompt: LineId) -> Self {
        CommandRow {
            text: text.to_string(),
            exit,
            finished: exit.is_some(),
            age,
            prompt,
        }
    }

    /// What the row's **label** says: the command's text.
    pub fn label(&self) -> String {
        if self.text.is_empty() {
            emuterra_session::tr!(NO_TEXT).to_string()
        } else {
            self.text.clone()
        }
    }

    /// What the row's **detail** says: the status and the age.
    ///
    /// *running* for a command that has not finished, and the status itself for
    /// one that has: a command that exited **1** and a command that exited
    /// **0** are different facts, and a page that said "done" for both would
    /// have thrown one of them away.
    ///
    /// The **catalogue's** sentence, and two of them: the status and the age
    /// are two facts, and a page that wrote them in one string could not put
    /// them in two languages.
    pub fn detail(&self) -> String {
        let status = match self.exit {
            Some(code) => {
                let code = code.to_string();
                emuterra_session::tr!("commands-page.exit", "code" => &code)
            }
            None if self.finished => emuterra_session::tr!("commands-page.finished").to_string(),
            None => emuterra_session::tr!("commands-page.running").to_string(),
        };
        let age = self.age.to_string();
        emuterra_session::tr!(DETAIL_KEY, "status" => &status, "age" => &age)
    }
}

/// The rows of the list, from the pane's commands.
///
/// ## Why the age is computed **here**
///
/// Because the age is a fact about the **history** — how many lines are
/// between the command's prompt and the line the pane's cursor is on — and the
/// grid's own `Command` does not carry it: the grid knows the prompt's **id**,
/// and the id says nothing about how much has been printed since.
///
/// `first_id` is the grid's oldest line id and `last_row` the **global** index
/// of the line the pane's cursor is on (the history **and** the screen). The
/// age is then `last_row - (prompt - first_id)`: the number of lines between
/// the prompt and the newest line, which is what "how many lines ago" means to
/// the person reading it.
pub fn command_rows(commands: &[Command], first_id: LineId, last_row: usize) -> Vec<CommandRow> {
    commands
        .iter()
        .enumerate()
        .filter(|(_, command)| !command.text.trim().is_empty())
        .map(|(index_in_history, command)| {
            let index = command.prompt.0.saturating_sub(first_id.0) as usize;
            let age = last_row.saturating_sub(index);
            CommandRow {
                text: command.text.clone(),
                exit: command.exit,
                finished: index_in_history > 0 || command.exit.is_some(),
                age,
                prompt: command.prompt,
            }
        })
        .collect()
}

/// The summary line: how many commands, and in which order.
///
/// The **catalogue's** sentence, and the count is counted the catalogue's way.
pub fn summary(rows: &[CommandRow]) -> String {
    let count = rows.len();
    let text = count.to_string();
    emuterra_session::tr_counted!(SUMMARY_KEYS, count, "count" => &text)
}

/// The sentence the status strip carries when the history is too big to read.
///
/// The **bound is named**, because a refusal without a number is a refusal the
/// person cannot argue with: they cannot tell whether their history is ten
/// lines too long or a million.
pub fn refusal(history_rows: usize) -> String {
    emuterra_session::tr!(
        "commands-page.refusal",
        "rows" => &history_rows.to_string(),
        "bound" => &MAX_HISTORY_ROWS.to_string()
    )
}

/// Which part of the Commands page the **keyboard** is in.
///
/// One kind of place, and the page's own: the **rows** (the commands). The
/// page has **no foot** — its only answer is `Enter` on a row, and a button
/// that only opens a thing that is already open is a button nobody needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CommandsRegion {
    /// The **rows** — the commands themselves.
    #[default]
    Rows,
}

/// What a key did to the Commands page.
///
/// The same shape the Help page's [`crate::help_page::PageKey`] has, and for
/// the same reason: **the page decides what a key means**, and the window
/// acts on the answer. A key the page does not want is `Pass`, and it reaches
/// the shell behind the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandsKey {
    /// The key is **not** the page's — it reaches the shell behind it.
    Pass,
    /// The selection moves **up**.
    Up,
    /// The selection moves **down**.
    Down,
    /// The page scrolls **up**.
    PageUp,
    /// The page scrolls **down**.
    PageDown,
    /// The selection goes to the **newest** command.
    First,
    /// The selection goes to the **oldest** command.
    Last,
    /// The focused thing is **activated** — `Enter`.
    Activate,
    /// The focused thing is **left** — `Esc`.
    Leave,
}

/// What the key means to the page, given the region the keyboard is in.
///
/// The **focused region** takes the keys it needs, and **every other key
/// reaches the terminal behind the page**: a page is not a keyboard trap, and
/// the terminal behind a page is still running, so a person reading the
/// history can type a command.
///
/// A modified key is never the page's: `Ctrl`+`Tab`, `Ctrl`+`Q` and
/// `Ctrl`+`C` are the **window's** and the **program's**, in every region.
pub fn page_key(region: CommandsRegion, key: &emuterra_termcore::Key) -> CommandsKey {
    use emuterra_termcore::KeyCode;
    if key.ctrl || key.alt {
        return CommandsKey::Pass;
    }
    match region {
        CommandsRegion::Rows => match key.code {
            KeyCode::Up => CommandsKey::Up,
            KeyCode::Down => CommandsKey::Down,
            KeyCode::PageUp => CommandsKey::PageUp,
            KeyCode::PageDown => CommandsKey::PageDown,
            KeyCode::Home => CommandsKey::First,
            KeyCode::End => CommandsKey::Last,
            KeyCode::Enter => CommandsKey::Activate,
            KeyCode::Escape => CommandsKey::Leave,
            _ => CommandsKey::Pass,
        },
    }
}

/// The page's commands and the page's own state.
///
/// The commands are held **here** and not in a panel's rows: the rows a panel
/// drew were a **second** copy of the history, and a copy drifts. The page
/// draws the commands themselves.
#[derive(Debug, Clone)]
pub struct CommandsPage {
    rows: Vec<CommandRow>,
    /// The **chosen** command — the index into the rows.
    selected: Option<usize>,
    /// The first visible row.
    scroll: usize,
    /// The region the keyboard is in.
    region: CommandsRegion,
}

impl CommandsPage {
    /// The page for these commands.
    pub fn new(rows: Vec<CommandRow>) -> Self {
        Self {
            rows,
            selected: None,
            scroll: 0,
            region: CommandsRegion::Rows,
        }
    }

    /// The region's keyboard is in.
    pub fn region(&self) -> CommandsRegion {
        self.region
    }

    /// Moves the keyboard to `region`.
    pub fn set_region(&mut self, region: CommandsRegion) {
        self.region = region;
    }

    /// The commands the page lists.
    pub fn rows(&self) -> &[CommandRow] {
        &self.rows
    }

    /// The summary line: how many commands, and in which order.
    pub fn summary(&self) -> String {
        summary(&self.rows)
    }

    /// The index of the **chosen** command, if there is one.
    pub fn selected_index(&self) -> Option<usize> {
        self.selected
    }

    /// The **chosen** command's index — the first one when nothing is chosen
    /// yet.
    ///
    /// The first one: a list that nobody has chosen in yet still has a
    /// **first** row, and `Enter` on it answers for that row — the answer the
    /// panel gave before the page did.
    pub fn chosen_index(&self) -> Option<usize> {
        self.selected_index()
            .or_else(|| self.rows.first().map(|_| 0))
    }

    /// Chooses the command at `index`, and says whether the choice moved.
    pub fn select(&mut self, index: usize) -> bool {
        if self.selected == Some(index) {
            return false;
        }
        self.selected = Some(index);
        true
    }

    /// Moves the choice by `step` rows, and says whether it moved.
    ///
    /// The clamp is the list's own: `Down` at the last row stays on it.
    pub fn move_selection(&mut self, step: isize) -> bool {
        if self.rows.is_empty() {
            return false;
        }
        let last = self.rows.len() - 1;
        let next = match self.selected {
            None => 0,
            Some(current) if step < 0 => current.saturating_sub(step.unsigned_abs()),
            Some(current) => (current + step as usize).min(last),
        };
        let changed = self.selected != Some(next);
        self.selected = Some(next);
        changed
    }

    /// Chooses the first or the last command.
    pub fn select_end(&mut self, last: bool) {
        if !self.rows.is_empty() {
            self.selected = Some(if last { self.rows.len() - 1 } else { 0 });
        }
    }

    /// Keeps the scroll from passing the last full page of `visible` rows, so
    /// that one step back moves at once.
    pub fn clamp_scroll(&mut self, visible: usize) {
        self.scroll = self.scroll.min(self.rows.len().saturating_sub(visible));
    }

    /// The first visible row — the page's scroll.
    pub fn scroll(&self) -> usize {
        self.scroll
    }

    /// Moves the page's **scroll** by `delta` rows, and says whether it
    /// moved.
    pub fn scroll_by(&mut self, delta: isize) -> bool {
        let last = self.rows.len().saturating_sub(1);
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

    /// Brings the **chosen** command on screen, and says whether the scroll
    /// moved.
    pub fn reveal(&mut self, visible: usize) -> bool {
        if visible == 0 {
            return false;
        }
        let Some(index) = self.selected else {
            return false;
        };
        let last = self.rows.len().saturating_sub(visible);
        let next = if index < self.scroll {
            index
        } else if index >= self.scroll + visible {
            index + 1 - visible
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
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(text: &str, exit: Option<i32>, prompt: u64) -> Command {
        Command {
            prompt: LineId(prompt),
            text: text.to_string(),
            output: None,
            exit,
        }
    }

    #[test]
    fn the_age_is_the_number_of_rows_below_the_prompt() {
        let commands = vec![command("ls", Some(0), 10), command("pwd", Some(1), 20)];
        // The cursor is on the global row `30`: the first command's prompt is
        // the oldest of the rows below it.
        let rows = command_rows(&commands, LineId(10), 30);
        assert_eq!(rows[0].age, 30);
        assert_eq!(rows[1].age, 20);
    }

    #[test]
    fn a_running_command_says_so() {
        let row = CommandRow::new("sleep 10", None, 3, LineId(10));
        let detail = row.detail();
        assert!(detail.contains("running"), "{detail}");
        assert!(detail.contains('3'), "{detail}");
        let row = CommandRow::new("ls", Some(1), 3, LineId(10));
        let detail = row.detail();
        assert!(detail.contains("exit 1"), "{detail}");
    }

    #[test]
    fn empty_candidates_are_omitted_and_older_unknown_statuses_are_finished() {
        let commands = vec![
            command("  \t", None, 30),
            command("whoami", None, 20),
            command("ls", Some(0), 10),
        ];

        let rows = command_rows(&commands, LineId(10), 30);

        assert_eq!(rows.len(), 2, "blank input is not a command: {rows:?}");
        assert_eq!(rows[0].text, "whoami");
        assert!(rows[0].finished);
        assert!(rows[0].detail().contains("finished"));
        assert_eq!(rows[1].text, "ls");
        assert!(rows[1].finished);
    }

    #[test]
    fn the_refusal_names_the_bound() {
        let sentence = refusal(1_000_000);
        assert!(sentence.contains("1000000"), "{sentence}");
        assert!(
            sentence.contains(&MAX_HISTORY_ROWS.to_string()),
            "{sentence}"
        );
    }
}
