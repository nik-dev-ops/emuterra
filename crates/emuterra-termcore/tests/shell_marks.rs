//! ## What is being claimed
//!
//! A shell that says where its prompt is, where the command's text is, where
//! the output starts and how the command ended gives a terminal something no
//! other program can: the **commands** of the session, as facts about the
//! text on the screen.
//!
//! | Letter | Name | What the source says |
//! |--------|------|----------------------|
//! | `A` | `FTCS_PROMPT` | *"Sent just before start of shell prompt."* |
//! | `B` | `FTCS_COMMAND_START` | *"Sent just after end of shell prompt, before the user-entered command."* |
//! | `C` | `FTCS_COMMAND_EXECUTED` | *"Sent just before start of command output."* |
//! | `D ; <status>` | `FTCS_COMMAND_FINISHED` | *"[Ps] is the command's exit status, a number in the range 0-255."* |
//!
//! ## The rules that are not obvious
//!
//! * **The marks live on the row.** A side table of `(index, mark)` would
//!   hold indices, and an index slides: the history is trimmed, the rows are
//!   re-laid, and the mark would end up on other text.
//! * **The alternate screen ignores them.** A full-screen program is not a
//!   shell, and a prompt inside `vim` is not a prompt.
//! * **A `D` after a `B` and before a `C` is an abort**, and the protocol
//!   says the command is *deleted*: *"All state associated with the
//!   preceding prompt and the command until its receipt will be deleted."*
//! * **A `D` with neither a `B` nor a `C` before it is ignored**: *"If
//!   neither FTCS_COMMAND_START nor FTCS_COMMAND_EXECUTED was sent prior to
//!   FTCS_COMMAND_FINISHED it should be ignored."*
//! * **The bound.** At most `terminal.shell_marks_max` lines carry marks,
//!   and the oldest marks are the ones that go — so a hostile stream of
//!   `OSC 133` costs a bounded amount.

use emuterra_termcore::{Command, Grid, Limits, Terminal};

/// `OSC 133 ; <letter>` — with the `BEL` terminator.
fn mark(letter: &str) -> Vec<u8> {
    format!("\x1b]133;{letter}\x07").into_bytes()
}

/// `OSC 133 ; D ; <status>`.
fn finished(status: i32) -> Vec<u8> {
    format!("\x1b]133;D;{status}\x07").into_bytes()
}

/// A terminal with the given bounds.
fn terminal(cols: u16, rows: u16, limits: Limits) -> Terminal {
    Terminal::with_limits(cols, rows, limits)
}

/// The commands of the session, newest first.
fn commands(term: &Terminal) -> Vec<Command> {
    term.grid().commands()
}

/// One command, typed at a prompt, run, and finished.
///
/// The flow is the one a shell with the integration produces:
///
/// ```text
/// OSC 133;A          the prompt starts
/// "$ "               the prompt is printed
/// OSC 133;B          the command's text starts here
/// "ls -la"           the user types it
/// OSC 133;C          the output starts
/// "file1"            the output
/// OSC 133;D;0        the command finished with 0
/// ```
fn one_command(term: &mut Terminal, text: &str, status: i32) {
    term.advance(&mark("A"));
    term.advance(b"$ ");
    term.advance(&mark("B"));
    term.advance(text.as_bytes());
    term.advance(b"\r\n");
    term.advance(&mark("C"));
    term.advance(b"file1\r\n");
    term.advance(&finished(status));
}

#[test]
fn a_b_c_d_make_one_command_with_its_exit_code() {
    let mut term = terminal(40, 10, Limits::default());
    one_command(&mut term, "ls -la", 0);

    let commands = commands(&term);
    assert_eq!(
        commands.len(),
        1,
        "one command was typed, run and finished: {commands:?}"
    );
    let command = &commands[0];
    assert_eq!(
        command.exit,
        Some(0),
        "the command finished with the status the `D` carried"
    );
    assert_eq!(
        command.text, "ls -la",
        "the text is what was typed between the `B` and the `C`"
    );
    assert!(
        command.output.is_some(),
        "the `C` says where the output began, so the command knows its output"
    );
}

#[test]
fn the_command_text_is_between_b_and_c() {
    let mut term = terminal(40, 10, Limits::default());
    // A prompt with text in front of the command, so that a text that starts
    // at the row's beginning would be caught.
    term.advance(&mark("A"));
    term.advance(b"user@host:~$ ");
    term.advance(&mark("B"));
    term.advance(b"echo hello\r\n");
    term.advance(&mark("C"));
    term.advance(b"hello\r\n");
    term.advance(&finished(0));

    let commands = commands(&term);
    assert_eq!(commands.len(), 1, "one command: {commands:?}");
    assert_eq!(
        commands[0].text, "echo hello",
        "the text starts at the `B` and not at the beginning of the row"
    );
}

#[test]
fn marks_survive_the_history_and_its_blocks() {
    // A history that keeps two plain rows and packs the older ones into
    // blocks of two: the command's rows end up **inside a compressed
    // block**, and the marks have to come back out of it.
    let limits = Limits {
        scrollback: 100,
        scrollback_hot_lines: 4,
        scrollback_block_lines: 2,
        ..Limits::default()
    };
    let mut term = terminal(40, 4, limits);
    one_command(&mut term, "ls -la", 0);

    // Enough output to push the command's rows out of the plain rows and
    // into a block.
    for i in 0..12 {
        term.advance(format!("filler {i}\r\n").as_bytes());
    }
    assert!(
        term.grid().scrollback_len() > 4,
        "the history holds more lines than the plain area, so some are in blocks"
    );

    let commands = commands(&term);
    assert_eq!(
        commands.len(),
        1,
        "the command is still there after it went into a block: {commands:?}"
    );
    assert_eq!(commands[0].text, "ls -la", "the text survived the block");
    assert_eq!(commands[0].exit, Some(0), "the status survived the block");
}

#[test]
fn marks_survive_a_reflow_on_the_first_row() {
    let mut term = terminal(12, 6, Limits::default());
    term.advance(&mark("A"));
    term.advance(b"$ ");
    term.advance(&mark("B"));
    term.advance(b"a-very-long-command\r\n");
    term.advance(&mark("C"));
    term.advance(b"out\r\n");
    term.advance(&finished(3));

    // The window is widened: the rows are re-laid, and the marks have to go
    // with them — **on the first row of the logical line**, with the `B`'s
    // column turned into an offset into it.
    term.grid_mut().resize(40, 6);

    let commands = commands(&term);
    assert_eq!(
        commands.len(),
        1,
        "the command survived the re-lay: {commands:?}"
    );
    assert_eq!(
        commands[0].text, "a-very-long-command",
        "the text is the same after the rows were re-laid"
    );
    assert_eq!(commands[0].exit, Some(3), "the status survived the re-lay");
}

#[test]
fn the_alternate_screen_ignores_marks() {
    let mut term = terminal(40, 10, Limits::default());
    // The alternate screen: a full-screen program is not a shell.
    term.advance(b"\x1b[?1049h");
    one_command(&mut term, "ls -la", 0);

    assert!(
        commands(&term).is_empty(),
        "a prompt inside a full-screen program is not a prompt: {:?}",
        commands(&term)
    );
}

#[test]
fn marks_beyond_the_bound_clear_the_oldest() {
    // At most three lines may carry marks, and one command needs three of
    // them: the prompt's row, the output's row and the row the `D` landed
    // on. So the first command fits exactly, and the second command's first
    // mark pushes the bound over — and the **oldest** marks are the ones
    // that go.
    let limits = Limits {
        shell_marks_max: 3,
        ..Limits::default()
    };
    let mut term = terminal(40, 10, limits);
    one_command(&mut term, "ls -la", 0);
    assert_eq!(commands(&term).len(), 1, "the first command is there");

    one_command(&mut term, "echo hello", 0);
    let commands = commands(&term);
    assert_eq!(
        commands.len(),
        1,
        "only the newest command is left: the oldest one's marks were cleared \
         to stay inside the bound: {commands:?}"
    );
    assert_eq!(
        commands[0].text, "echo hello",
        "the command that is left is the newer one"
    );
}

#[test]
fn a_d_without_a_prompt_is_ignored() {
    let mut term = terminal(40, 10, Limits::default());
    term.advance(&finished(0));
    term.advance(b"some output\r\n");

    assert!(
        commands(&term).is_empty(),
        "a `D` with neither a `B` nor a `C` before it is ignored: {:?}",
        commands(&term)
    );
}

#[test]
fn an_unknown_letter_changes_nothing() {
    let mut term = terminal(40, 10, Limits::default());
    term.advance(b"\x1b]133;X\x07");
    term.advance(b"\x1b]133;\x07");
    term.advance(b"some output\r\n");

    assert!(
        commands(&term).is_empty(),
        "a letter that is not one of the four changes nothing: {:?}",
        commands(&term)
    );
}

#[test]
fn a_d_after_a_b_and_before_a_c_aborts_the_command() {
    let mut term = terminal(40, 10, Limits::default());
    term.advance(&mark("A"));
    term.advance(b"$ ");
    term.advance(&mark("B"));
    term.advance(b"sleep 100\r\n");
    // The command was interrupted: the `D` comes before the `C`, and the
    // protocol says the command is deleted.
    term.advance(&finished(0));

    assert!(
        commands(&term).is_empty(),
        "an aborted command is deleted, not shown: {:?}",
        commands(&term)
    );
}

#[test]
fn the_commands_are_newest_first() {
    let mut term = terminal(40, 20, Limits::default());
    one_command(&mut term, "first", 0);
    one_command(&mut term, "second", 1);

    let commands = commands(&term);
    assert_eq!(commands.len(), 2, "two commands: {commands:?}");
    assert_eq!(commands[0].text, "second", "the newest command is first");
    assert_eq!(commands[1].text, "first", "the older command is second");
}

#[test]
fn a_command_that_is_still_running_has_no_exit() {
    let mut term = terminal(40, 20, Limits::default());
    term.advance(&mark("A"));
    term.advance(b"$ ");
    term.advance(&mark("B"));
    term.advance(b"sleep 100\r\n");

    let commands = commands(&term);
    assert_eq!(commands.len(), 1, "one command: {commands:?}");
    assert_eq!(commands[0].text, "sleep 100", "the text is there");
    assert_eq!(
        commands[0].exit, None,
        "the command has not finished, so it has no status"
    );
}

/// The schema's default and the engine's constant are the same number.
///
/// `emuterra-session` does not depend on this crate — the edge would put the
/// terminal engine into the CLI's closure — so the default is written down
/// twice and **checked** here, the same arrangement as
/// `tests/scrollback_defaults.rs`.
#[test]
fn the_schema_default_and_the_engine_constant_are_the_same() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(std::path::Path::parent)
        .expect("the crate sits in <repo>/crates/<name>");
    let source = root.join("crates/emuterra-session/src/defaults");
    let Ok(text) = read_session_defaults(&source) else {
        eprintln!(
            "skipping: `{}` is not here — this is not an Emuterra check-out",
            source.display()
        );
        return;
    };
    let needle = "\"terminal.shell_marks_max\",";
    let at = text
        .find(needle)
        .unwrap_or_else(|| panic!("the schema must carry `terminal.shell_marks_max`"))
        + needle.len();
    let rest = text[at..].trim_start();
    let rest = rest.strip_prefix('"').expect("the default is a string");
    let end = rest.find('"').expect("the default is a string");
    let schema: usize = rest[..end].parse().expect("the default is a number");
    assert_eq!(
        schema,
        emuterra_termcore::DEFAULT_SHELL_MARKS_MAX,
        "`terminal.shell_marks_max` is {schema} in the schema and {} in the \
         engine — the two must be the same number",
        emuterra_termcore::DEFAULT_SHELL_MARKS_MAX
    );
}

/// The grid's own marks are what the derivation reads.
#[test]
fn the_marks_are_on_the_row() {
    let mut term = terminal(40, 10, Limits::default());
    term.advance(&mark("A"));
    term.advance(b"$ ");
    term.advance(&mark("B"));

    let grid: &Grid = term.grid();
    let first = grid.line_id_of(0);
    let marks = grid.line(first).expect("the row is there").marks();
    assert!(marks.prompt, "the row carries the prompt mark");
    assert_eq!(
        marks.command_col,
        Some(2),
        "the row carries the column the command's text starts at"
    );
}

/// A terminal with an **unbounded** scrollback of a million lines.
///
/// The shape is the schema's own: 20 000 hot lines, blocks of 256, and
/// nothing spilled to disk (the claim is about the work, not about the file).
fn a_million_lines() -> Terminal {
    let mut term = Terminal::with_limits(
        40,
        24,
        Limits {
            scrollback: 0,
            scrollback_hot_lines: 20_000,
            scrollback_block_lines: 256,
            scrollback_memory_lines: 0,
            ..Limits::default()
        },
    );
    let packet: Vec<u8> = (0..1_000_000)
        .flat_map(|i| format!("row-{i:07}\r\n").into_bytes())
        .collect();
    term.advance(&packet);
    term
}

/// The command list of a million lines is **linear** in the rows.
///
/// ## What was wrong
///
/// `Grid::commands` walked every row of the history, and every row was a
/// lookup that **walked the block list from the front** — so the list was
/// quadratic as well: it **measured** **1.63 s** for the
/// commands of a million lines, and *Terminal → Commands…* froze the window
/// for a second and a half.
///
/// ## The claim
///
/// The rows are read through **one walk** and the blocks are found through
/// their **offsets**, so the list costs what the rows cost.
///
/// The two numbers are the same two the copy's test asks for: the **bound**
/// and the **ratio** (a million rows cost at most **twenty times** a
/// hundred thousand rows — a quadratic list would cost a hundred times).
///
/// The bound is asserted in a **release** build only, for the reason
/// `crates/emuterra-termcore/tests/syntax.rs` gives.
#[test]
fn the_commands_of_a_million_lines_are_linear() {
    if cfg!(debug_assertions) {
        eprintln!(
            "skipped: the timing bound is asserted in a release build only \
             (the same rule as tests/syntax.rs)"
        );
        return;
    }
    let term = a_million_lines();
    let grid = term.grid();
    let total = grid.scrollback_len();
    assert!(
        total > 990_000,
        "the fixture pushed a million lines and the history holds {total}"
    );

    let mut slowest = std::time::Duration::ZERO;
    let mut found = Vec::new();
    for _ in 0..5 {
        let started = std::time::Instant::now();
        found = grid.commands();
        let elapsed = started.elapsed();
        slowest = slowest.max(elapsed);
    }
    assert!(
        found.is_empty(),
        "the fixture printed no marks, so there are no commands — and the list \
         still walked every row"
    );

    // The **tenth** of the history, read the same way: the ratio is the claim.
    let mut tenth = Terminal::with_limits(
        40,
        24,
        Limits {
            scrollback: 0,
            scrollback_hot_lines: 20_000,
            scrollback_block_lines: 256,
            scrollback_memory_lines: 0,
            ..Limits::default()
        },
    );
    let packet: Vec<u8> = (0..100_000)
        .flat_map(|i| format!("row-{i:07}\r\n").into_bytes())
        .collect();
    tenth.advance(&packet);
    let mut slowest_tenth = std::time::Duration::ZERO;
    for _ in 0..5 {
        let started = std::time::Instant::now();
        let _ = tenth.grid().commands();
        let elapsed = started.elapsed();
        slowest_tenth = slowest_tenth.max(elapsed);
    }

    let bound = std::time::Duration::from_secs(1);
    assert!(
        slowest <= bound,
        "the command list of a million lines took {slowest:?} and the bound is \
         {bound:?}"
    );
    let ratio = slowest.as_secs_f64() / slowest_tenth.as_secs_f64().max(1e-9);
    assert!(
        ratio <= 20.0,
        "a million rows cost {ratio:.1} times a hundred thousand rows ({slowest:?} \
         against {slowest_tenth:?}); a list that was quadratic again would cost a \
         hundred times"
    );
    eprintln!(
        "the commands of {total} rows took {slowest:?} and a tenth of it \
         {slowest_tenth:?} (a ratio of {ratio:.1})"
    );
}

/// The session crate's settings table: `defaults/` is split into `mod.rs` and
/// its parts, so the source is every file of that directory, in
/// name order, read as one text.
fn read_session_defaults(dir: &std::path::Path) -> std::io::Result<String> {
    let mut files: Vec<_> = std::fs::read_dir(dir)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "rs"))
        .collect();
    files.sort();
    let mut text = String::new();
    for f in files {
        text.push_str(&std::fs::read_to_string(f)?);
        text.push('\n');
    }
    Ok(text)
}
