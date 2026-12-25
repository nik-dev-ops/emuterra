//! **A keyboard-only walk of search and copy mode**.
//!
//! ## What this file proves
//!
//! The walk is recorded as steps and
//! outcomes: **search**, **enter copy mode**, **select**, **yank**, **paste the
//! yank into the shell**, **jump to the previous prompt** and **`F3`**. This is
//! that walk, written as one test so the transcript is reproduced by a command
//! rather than by a person with a notepad.
//!
//! Every key goes through the **window's own** path — [`TerminalApp::press`] and
//! [`TerminalApp::apply`] — and the bytes the program receives are read off a
//! **recording transport**. The clipboard is a [`MemoryClipboard`] the test can
//! read, so "the yank copied what the selection held" and "the paste wrote it to
//! the shell" are claims about **bytes**, not about fields.

use std::io;
use std::sync::{Arc, Mutex};

use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::{Bindings, CopyConfig, Focus};
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::clipboard::{ClipError, Clipboard, MemoryClipboard};
use emuterra_ui::mouse::MouseConfig;
use emuterra_ui::session::Session;
use emuterra_ui::transport::{Transport, TransportExit};

/// The window this file draws at.
const WINDOW: (u32, u32) = (900, 700);

/// `OSC 133 ; <letter> ST` — the shell's marks.
fn mark(letter: &str) -> String {
    format!("\x1b]133;{letter}\x1b\\")
}

/// A transport that keeps every byte the window writes to the program.
struct Recorder {
    written: Arc<Mutex<Vec<u8>>>,
}

impl Transport for Recorder {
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

/// A clipboard that shares what it holds with the test.
struct SharedClipboard(Arc<Mutex<MemoryClipboard>>);

impl Clipboard for SharedClipboard {
    fn set_text(&mut self, text: &str) -> Result<(), ClipError> {
        self.0.lock().expect("the clipboard's lock").set_text(text)
    }

    fn set_html(&mut self, html: &str, alt_text: &str) -> Result<(), ClipError> {
        self.0
            .lock()
            .expect("the clipboard's lock")
            .set_html(html, alt_text)
    }

    fn get_text(&self) -> Result<String, ClipError> {
        self.0.lock().expect("the clipboard's lock").get_text()
    }

    fn has_text(&self) -> bool {
        self.0.lock().expect("the clipboard's lock").has_text()
    }

    fn is_available(&self) -> bool {
        self.0.lock().expect("the clipboard's lock").is_available()
    }
}

struct Fixture {
    app: emuterra_ui::TerminalApp,
    written: Arc<Mutex<Vec<u8>>>,
    clipboard: Arc<Mutex<MemoryClipboard>>,
}

impl Fixture {
    fn sent(&self) -> Vec<u8> {
        self.written.lock().expect("the recorder's lock").clone()
    }

    fn clear_sent(&self) {
        self.written.lock().expect("the recorder's lock").clear();
    }

    fn clipboard_text(&self) -> String {
        self.clipboard
            .lock()
            .expect("the clipboard's lock")
            .get_text()
            .unwrap_or_default()
    }

    /// The row the view's **top** is on, counted from the oldest row there is.
    fn top_row(&self) -> usize {
        let grid = self.app.active_session().expect("a pane").terminal().grid();
        let total = grid.scrollback_len() + grid.rows() as usize;
        total - grid.rows() as usize - grid.viewport_top()
    }

    fn newest_prompt_row(&self) -> usize {
        let grid = self.app.active_session().expect("a pane").terminal().grid();
        let prompts = grid.prompt_lines();
        let newest = prompts.last().expect("a prompt");
        (newest.0 - grid.first_line_id().0) as usize
    }
}

/// The window over a recording transport and a clipboard the test can read.
fn a_window() -> Fixture {
    let settings = emuterra_session::Settings::default();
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
    let clipboard = Arc::new(Mutex::new(MemoryClipboard::new()));
    let mut app = emuterra_ui::TerminalApp::with_session(
        "hosts",
        session,
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    )
    .with_mouse_config(MouseConfig::from_settings(&settings))
    .with_clipboard(Box::new(SharedClipboard(clipboard.clone())))
    .with_copy_config(CopyConfig::from_settings(&settings));
    app.refresh_hits(WINDOW);
    Fixture {
        app,
        written,
        clipboard,
    }
}

/// The terminal the walk starts in: **two** marked commands, then enough output
/// to put both prompts into the history, so `Alt+Up` has somewhere to go.
///
/// The output holds the word `filler` on every line, so the search has several
/// matches and the copy mode has a word to select.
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
    f.app
        .active_session_mut()
        .expect("a pane with a session")
        .terminal_mut()
        .advance(text.as_bytes());
    f
}

/// One key, with only the modifiers asked for.
fn key(code: KeyCode, ctrl: bool, shift: bool, alt: bool) -> Key {
    Key {
        code,
        ctrl,
        shift,
        alt,
    }
}

fn typed(c: char) -> Key {
    key(KeyCode::Char(c), false, c.is_uppercase(), false)
}

/// Presses a key through the window's own path and carries out what it means.
fn press(app: &mut emuterra_ui::TerminalApp, key: Key) {
    if let Some(action) = app.press(key) {
        app.apply(action);
    }
}

fn step(n: usize, what: &str) {
    println!("STEP {n}: {what}");
}

#[test]
fn search_and_copy_mode_work_without_the_pointer() {
    let mut f = a_terminal_with_two_commands();
    let mut n = 0;

    // 1. The start: the terminal has the keyboard and the history has the two
    //    marked commands.
    n += 1;
    step(
        n,
        "start: the terminal has the keyboard, and two commands are in the history",
    );
    assert_eq!(f.app.focus(), Focus::Terminal);
    assert_eq!(
        f.sent(),
        Vec::<u8>::new(),
        "nothing had been typed yet, so nothing may have reached the program"
    );

    // 2. Search: `Ctrl+Shift+F`, the needle typed through the field, `Enter`.
    n += 1;
    step(
        n,
        "Ctrl+Shift+F opens the search; `filler` finds several matches",
    );
    press(&mut f.app, key(KeyCode::Char('F'), true, true, false));
    assert!(
        f.app.search_is_open(),
        "`Ctrl+Shift+F` opened no search bar"
    );
    for c in "filler".chars() {
        press(&mut f.app, typed(c));
    }
    press(&mut f.app, key(KeyCode::Enter, false, false, false));
    assert!(
        !f.app.search_matches().is_empty(),
        "the search found nothing: {}",
        f.app.note()
    );
    assert!(
        f.app.search_position().is_some(),
        "the search found matches but no current one"
    );
    println!(
        "       the bar says `{}`; {} match(es), current {:?}",
        f.app.note(),
        f.app.search_matches().len(),
        f.app.search_position()
    );

    // 3. `Esc` closes the bar and gives the keyboard back — the copy-mode chord
    //    is the window's, and a field that still had the keyboard would type
    //    the chord into it.
    n += 1;
    step(n, "Esc closes the search and the terminal has the keyboard");
    press(&mut f.app, key(KeyCode::Escape, false, false, false));
    assert!(!f.app.search_is_open(), "`Esc` did not close the search");
    assert_eq!(f.app.focus(), Focus::Terminal);

    // 4. Copy mode: `Ctrl+Shift+Space`. Nothing reaches the program.
    n += 1;
    step(
        n,
        "Ctrl+Shift+Space enters copy mode; nothing reaches the program",
    );
    let before = f.sent().len();
    press(&mut f.app, key(KeyCode::Char(' '), true, true, false));
    assert!(
        f.app.copy_mode_is_on(),
        "the chord did not enter copy mode: {}",
        f.app.note()
    );
    assert_eq!(
        f.sent().len(),
        before,
        "the copy-mode chord reached the program"
    );

    // 5. Select: `v` starts a stream and `w` moves to the next word.
    n += 1;
    step(n, "`v` then `w` makes a selection in copy mode");
    press(&mut f.app, typed('v'));
    let first = f.app.selection().expect("`v` made no selection");
    let start = (
        first.anchor.line.0,
        first.anchor.col,
        first.head.line.0,
        first.head.col,
    );
    for _ in 0..4 {
        press(&mut f.app, typed('w'));
    }
    let selection = f.app.selection().expect("the selection was lost");
    let text = {
        let grid = f.app.active_session().expect("a pane").terminal().grid();
        selection.text(grid)
    };
    assert!(
        !text.is_empty(),
        "the selection copied nothing, and its ends are {start:?} -> {:?}",
        (selection.anchor.line.0, selection.head.line.0)
    );
    println!("       the selection holds `{text}`");

    // 6. Yank: `y` copies the selection through the same copy the chord uses.
    n += 1;
    step(n, "`y` yanks the selection to the clipboard");
    press(&mut f.app, typed('y'));
    assert!(!f.app.copy_mode_is_on(), "`y` did not leave copy mode");
    assert_eq!(
        f.clipboard_text(),
        text,
        "the clipboard does not hold the selection's text: {}",
        f.app.note()
    );
    println!("       the clipboard holds `{}`", f.clipboard_text());

    // 7. Paste the yank into the shell with `Ctrl+Shift+V`. The clipboard is a
    //    **word**, so the paste analyser has nothing to ask about.
    n += 1;
    step(n, "Ctrl+Shift+V pastes the yank into the shell");
    f.clear_sent();
    press(&mut f.app, key(KeyCode::Char('V'), true, true, false));
    let pasted = f.sent();
    assert_eq!(
        pasted,
        text.as_bytes().to_vec(),
        "the paste wrote something other than the yanked text: {}",
        f.app.note()
    );
    println!(
        "       the program received `{}`",
        String::from_utf8_lossy(&pasted)
    );

    // 8. The previous prompt: `Alt+Up` moves the view to the newest prompt, and
    //    a second `Alt+Up` to the one before it.
    n += 1;
    step(n, "Alt+Up jumps to the previous prompt");
    let second_prompt = f.newest_prompt_row();
    press(&mut f.app, key(KeyCode::Up, false, false, true));
    assert_eq!(
        f.top_row(),
        second_prompt,
        "`Alt+Up` did not move the view to the previous prompt: {}",
        f.app.note()
    );
    println!("       the view's top row is {second_prompt}");

    // 9. `F3` puts the last command back, with **no** line ending.
    n += 1;
    step(n, "F3 puts the last command back, without a line ending");
    f.clear_sent();
    press(&mut f.app, key(KeyCode::F(3), false, false, false));
    let rerun = f.sent();
    assert_eq!(
        rerun,
        b"pwd".to_vec(),
        "`F3` did not put the last command back, byte for byte: {}",
        f.app.note()
    );
    assert!(
        !rerun.contains(&b'\r') && !rerun.contains(&b'\n'),
        "`F3` sent a line ending, and a line ending runs the command"
    );
    println!(
        "       the program received `{}`",
        String::from_utf8_lossy(&rerun)
    );

    n += 1;
    step(
        n,
        "the walk is over: every step used the keyboard, and the bytes the program received are the claim",
    );
    println!("WALK: {n} steps, every one of them without the pointer");
}
