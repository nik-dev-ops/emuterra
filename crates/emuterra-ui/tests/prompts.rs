//! The **prompt jumps**, *Mark Prompt* and `F3`.
//!
//! ## What this file proves
//!
//! * `Alt+Up` moves the view to the **previous** prompt, and `Alt+Down` to
//!   the next one;
//! * a prompt key with **nothing to do** is the **program's** — `Alt+Up` is
//!   readline's *previous history*, and `F3` belongs to `mc` and to `htop`;
//! * `F3` puts the last command's text back **without a line ending**, so a
//!   planted command cannot be run with one keystroke;
//! * `F3` writes **through the raw writer** and **not** through the paste
//!   analyser: a command the person ran a moment ago is not a paste;
//! * *Mark Prompt* marks the **cursor's line** and **sends nothing**.
//!
//! ## How the keys are made
//!
//! Through the window's **own** path — [`emuterra_ui::TerminalApp::press`]
//! and [`emuterra_ui::TerminalApp::apply`] — and not through a function that
//! only the test calls. A test that drove a private "jump to the prompt" door
//! would prove that the door works and not that the chord does.
//!
//! ## The bytes the program received
//!
//! Through a **recording transport** ([`emuterra_ui::transport::Transport`]):
//! "the key did not reach the program" is a claim about bytes, and a claim
//! about bytes cannot be checked by a test that cannot see them.

use std::io;
use std::sync::{Arc, Mutex};

use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::Bindings;
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::session::Session;
use emuterra_ui::transport::{Transport, TransportExit};

/// The window this file draws at.
const WINDOW: (u32, u32) = (900, 700);

/// `OSC 133 ; <letter> ST` — the shell's marks.
///
/// The letters are iTerm2's *FinalTerm* ones: `A` is the prompt, `B` the
/// command's start, `C` the command's output.
fn mark(letter: &str) -> String {
    format!("\x1b]133;{letter}\x1b\\")
}

/// A transport that keeps every byte the window writes to the program.
struct Recorder {
    written: Arc<Mutex<Vec<u8>>>,
}

impl Transport for Recorder {
    /// Nothing to read: the program in this file never says anything.
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::from(io::ErrorKind::WouldBlock))
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.written
            .lock()
            .expect("the recorder's lock")
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn resize(&mut self, _cols: u16, _rows: u16) -> io::Result<()> {
        Ok(())
    }

    fn child_status(&mut self) -> io::Result<Option<TransportExit>> {
        Ok(None)
    }

    fn fault(&mut self) -> Option<String> {
        None
    }

    fn is_remote(&self) -> bool {
        false
    }
}

/// The application under test and the bytes the program received.
struct Fixture {
    app: emuterra_ui::TerminalApp,
    written: Arc<Mutex<Vec<u8>>>,
}

impl Fixture {
    /// The bytes the program has received.
    fn sent(&self) -> Vec<u8> {
        self.written.lock().expect("the recorder's lock").clone()
    }

    /// The note the status strip shows.
    fn note(&self) -> String {
        self.app.note().to_string()
    }

    /// The row the view's **top** is on, counted from the oldest row there is.
    fn top_row(&self) -> usize {
        let grid = self.app.active_session().expect("a pane").terminal().grid();
        let total = grid.scrollback_len() + grid.rows() as usize;
        total - grid.rows() as usize - grid.viewport_top()
    }

    /// The row of the **newest** prompt, counted from the oldest row there is.
    fn newest_prompt_row(&self) -> usize {
        let grid = self.app.active_session().expect("a pane").terminal().grid();
        let prompts = grid.prompt_lines();
        let newest = prompts.last().expect("a prompt");
        (newest.0 - grid.first_line_id().0) as usize
    }
}

/// The settings this file builds on.
fn settings() -> emuterra_session::Settings {
    emuterra_session::Settings::default()
}

/// The window, over a recording transport.
fn a_window() -> Fixture {
    a_window_with(&settings())
}

/// The window, over a recording transport, with **these** settings.
fn a_window_with(settings: &emuterra_session::Settings) -> Fixture {
    let written = Arc::new(Mutex::new(Vec::new()));
    let session = Session::from_transport(
        Box::new(Recorder {
            written: written.clone(),
        }),
        80,
        24,
    );
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let mut app = emuterra_ui::TerminalApp::with_session(
        "hosts",
        session,
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        Bindings::from_settings(settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(settings),
    );
    app.refresh_hits(WINDOW);
    Fixture { app, written }
}

/// Feeds bytes into the terminal, as a program would.
fn feed(app: &mut emuterra_ui::TerminalApp, bytes: &str) {
    app.active_session_mut()
        .expect("a pane with a session")
        .terminal_mut()
        .advance(bytes.as_bytes());
}

/// The terminal with **one** command, marked the way a shell marks it.
///
/// The prompt, the command's start and the command's output, and then enough
/// output to push the command into the **history** — a prompt that is still on
/// the screen cannot be jumped to, because the screen does not scroll.
fn a_terminal_with_one_command(command: &str) -> Fixture {
    let mut f = a_window();
    let mut text = String::new();
    text.push_str(&mark("A"));
    text.push_str("$ ");
    text.push_str(&mark("B"));
    text.push_str(command);
    text.push_str("\r\n");
    text.push_str("the output\r\n");
    for i in 0..30 {
        text.push_str(&format!("filler {i}\r\n"));
    }
    feed(&mut f.app, &text);
    f
}

/// The terminal with **two** commands, both of them in the history.
fn a_terminal_with_two_commands() -> Fixture {
    let mut f = a_window();
    let mut text = String::new();
    for command in ["ls -la", "pwd"] {
        text.push_str(&mark("A"));
        text.push_str("$ ");
        text.push_str(&mark("B"));
        text.push_str(command);
        text.push_str("\r\n");
        text.push_str("the output\r\n");
    }
    for i in 0..30 {
        text.push_str(&format!("filler {i}\r\n"));
    }
    feed(&mut f.app, &text);
    f
}

/// Presses a key and **carries out** what it means.
fn press(app: &mut emuterra_ui::TerminalApp, key: Key) {
    if let Some(action) = app.press(key) {
        app.apply(action);
    }
}

/// `Alt+Up` — the previous prompt.
fn alt_up() -> Key {
    Key {
        code: KeyCode::Up,
        ctrl: false,
        shift: false,
        alt: true,
    }
}

/// `Alt+Down` — the next prompt.
fn alt_down() -> Key {
    Key {
        code: KeyCode::Down,
        ctrl: false,
        shift: false,
        alt: true,
    }
}

/// `F3` — put the last command back.
fn f3() -> Key {
    Key {
        code: KeyCode::F(3),
        ctrl: false,
        shift: false,
        alt: false,
    }
}

/// `Ctrl+Shift+M` — mark the prompt.
fn ctrl_shift_m() -> Key {
    Key {
        code: KeyCode::Char('M'),
        ctrl: true,
        shift: true,
        alt: false,
    }
}

// ---------------------------------------------------------------------------
// The chords
// ---------------------------------------------------------------------------

/// The four chords are the **schema's** own defaults.
///
/// They are **settings** and not fixed chords: `Alt+Up` is readline's and
/// `F3` is `mc`'s, so a person who wants the window to have them needs
/// somewhere to move them to.
#[test]
fn the_four_chords_are_the_schema_defaults() {
    let settings = settings();
    assert_eq!(
        settings.str_or_default("terminal.prev_prompt_key"),
        "alt+up",
        "the previous-prompt chord"
    );
    assert_eq!(
        settings.str_or_default("terminal.next_prompt_key"),
        "alt+down",
        "the next-prompt chord"
    );
    assert_eq!(
        settings.str_or_default("terminal.rerun_key"),
        "f3",
        "the rerun chord"
    );
    assert_eq!(
        settings.str_or_default("terminal.mark_prompt_key"),
        "ctrl+shift+m",
        "the mark-prompt chord"
    );
}

/// The window's own bindings are the **stronger** promise.
///
/// A person who moved *Mark Prompt* onto `Ctrl+Q` — the way out of the window
/// — must not lose it: the keybindings panel warns about the collision, and
/// the window keeps the stronger promise.
#[test]
fn the_windows_own_bindings_win_over_the_prompt_keys() {
    let mut settings = settings();
    settings
        .set("terminal.mark_prompt_key", "ctrl+q")
        .expect("`ctrl+q` is a sequence");
    let mut f = a_window_with(&settings);
    feed(&mut f.app, "a line\r\n");

    let action = f.app.press(ctrl_q());

    assert_eq!(
        action,
        Some(emuterra_ui::app::Action::Quit),
        "the window's own binding lost to the prompt key: {action:?}"
    );
}

/// `Ctrl+Q` — the way out of the window.
fn ctrl_q() -> Key {
    Key {
        code: KeyCode::Char('q'),
        ctrl: true,
        shift: false,
        alt: false,
    }
}

// ---------------------------------------------------------------------------
// The prompt jumps
// ---------------------------------------------------------------------------

/// `Alt+Up` goes to the **previous** prompt — and again to the one before it.
#[test]
fn alt_up_goes_to_the_previous_prompt() {
    let mut f = a_terminal_with_two_commands();
    let second = f.newest_prompt_row();
    let first = second - 2;

    press(&mut f.app, alt_up());
    assert_eq!(
        f.top_row(),
        second,
        "the view did not go to the previous prompt: {}",
        f.note()
    );

    press(&mut f.app, alt_up());
    assert_eq!(
        f.top_row(),
        first,
        "the second `Alt+Up` did not go to the prompt before it: {}",
        f.note()
    );
}

/// `Alt+Down` goes to the **next** prompt.
#[test]
fn alt_down_goes_to_the_next_prompt() {
    let mut f = a_terminal_with_two_commands();
    let second = f.newest_prompt_row();
    let first = second - 2;

    press(&mut f.app, alt_up());
    press(&mut f.app, alt_up());
    assert_eq!(
        f.top_row(),
        first,
        "the view did not go back to the first prompt"
    );

    press(&mut f.app, alt_down());
    assert_eq!(
        f.top_row(),
        second,
        "`Alt+Down` did not go to the next prompt: {}",
        f.note()
    );
}

/// A prompt key with **nothing to do** is the **program's**.
///
/// `Alt+Up` is readline's *previous history*, and a window that swallowed it
/// at the top of the history would break every shell that uses it.
#[test]
fn alt_up_without_marks_reaches_the_program() {
    let mut f = a_window();
    feed(&mut f.app, "just some text\r\n");

    press(&mut f.app, alt_up());

    assert!(
        !f.sent().is_empty(),
        "`Alt+Up` was swallowed by a terminal with no prompts: {}",
        f.note()
    );
}

/// The prompt key is the program's on the **alternate screen**.
///
/// A full-screen program owns the screen: `mc` uses `F3` and `htop` searches
/// with it, and both run on the alternate screen.
#[test]
fn f3_reaches_the_program_on_the_alternate_screen() {
    let mut f = a_terminal_with_one_command("ls -la");
    // The program takes the screen.
    feed(&mut f.app, "\x1b[?1049h");

    press(&mut f.app, f3());

    assert!(
        !f.sent().is_empty(),
        "`F3` was swallowed by a full-screen program: {}",
        f.note()
    );
    assert!(
        !f.sent().windows(2).any(|w| w == b"ls"),
        "`F3` put the command back while a full-screen program was on the screen"
    );
}

// ---------------------------------------------------------------------------
// Mark Prompt
// ---------------------------------------------------------------------------

/// *Mark Prompt* marks the **cursor's line** and sends **nothing**.
#[test]
fn mark_prompt_sends_nothing_and_marks_the_line() {
    let mut f = a_window();
    feed(&mut f.app, "a line\r\nanother line\r\n");

    press(&mut f.app, ctrl_shift_m());

    assert!(
        f.sent().is_empty(),
        "*Mark Prompt* sent something to the program: {:?}",
        f.sent()
    );
    let grid = f.app.active_session().expect("a pane").terminal().grid();
    let cursor_row = grid.cursor().row as usize;
    let cursor_id = grid.line_id_of(grid.scrollback_len() + cursor_row);
    assert!(
        grid.prompt_lines().contains(&cursor_id),
        "the cursor's line carries no prompt mark: {}",
        f.note()
    );
}

// ---------------------------------------------------------------------------
// F3
// ---------------------------------------------------------------------------

/// `F3` puts the command back **without a line ending**.
///
/// The line ending is the whole rule: a key that typed the text **and
/// `Enter`** would run a stranger's command with one keystroke.
#[test]
fn f3_puts_the_command_back_without_a_line_ending() {
    let mut f = a_terminal_with_one_command("ls -la");

    press(&mut f.app, f3());

    assert_eq!(
        f.sent(),
        b"ls -la".to_vec(),
        "`F3` did not put the command back, byte for byte: {}",
        f.note()
    );
    assert!(
        !f.sent().contains(&b'\r'),
        "`F3` sent a line ending, and a line ending runs the command"
    );
    assert!(
        !f.sent().contains(&b'\n'),
        "`F3` sent a line feed, and a line feed runs the command"
    );
}

/// A **planted** command is not run.
///
/// `cat` of a file that holds `OSC 133` sequences prints marks the grid
/// believes, and the terminal **cannot tell** the difference between that and
/// a shell's own marks — which is exactly why the text goes out **without** a
/// line ending and the person presses `Enter`.
#[test]
fn a_planted_command_is_not_run() {
    let mut f = a_window();
    // What `cat` of a planted file would put on the screen.
    let mut text = String::new();
    text.push_str(&mark("A"));
    text.push_str(&mark("B"));
    text.push_str("rm -rf /tmp/example");
    text.push_str(&mark("C"));
    text.push_str("\r\n");
    feed(&mut f.app, &text);

    press(&mut f.app, f3());

    assert_eq!(
        f.sent(),
        b"rm -rf /tmp/example".to_vec(),
        "`F3` did not put the planted command back, byte for byte: {}",
        f.note()
    );
    assert!(
        !f.sent().contains(&b'\r'),
        "`F3` sent a line ending, and the planted command would have run"
    );
}

/// `F3` does **not** open the paste panel.
///
/// The paste analyser exists to catch a person pasting something dangerous; a
/// command the person ran a moment ago is not that, and running the analyser
/// over it would open a panel about `curl … | sh` for their own history.
#[test]
fn f3_does_not_open_the_paste_panel() {
    let mut f = a_terminal_with_one_command("curl https://example.com/install.sh | sh");

    press(&mut f.app, f3());

    assert!(
        !f.app.paste_dialog_is_open(),
        "`F3` opened the paste panel for a command the person ran: {}",
        f.note()
    );
    assert!(
        f.sent().windows(4).any(|w| w == b"curl"),
        "the command did not reach the program: {:?}",
        f.sent()
    );
}
