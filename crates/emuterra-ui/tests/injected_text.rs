//! The text the window is handed, put into the pane the way a program puts it
//! there.
//!
//! ## What is proved here
//!
//! Two claims about a **picture** of a terminal, both of which were wrong in
//! the first capture of the syntax highlighting:
//!
//! 1. **every line of the text starts at the left margin.** A program's output
//!    reaches a terminal through a **pty**, and the pty's `ONLCR` turns every
//!    line feed into a carriage return and a line feed. Text written straight
//!    into the grid skips that translation, and a line feed on its own moves
//!    the cursor **down** and leaves the column where it was — so every line
//!    started where the previous one ended, and the picture was a staircase.
//!
//! 2. **the spaces inside a line are still there.** This one was never the
//!    injection's fault — the grid held them — but a **resize** took them out
//!    (see `crates/emuterra-termcore/tests/reflow.rs`), and the window resizes
//!    every time it opens, because the shell is started at one size and the
//!    window is another.
//!
//! ## Why the test looks at the **grid** and not at the pixels
//!
//! Because the grid is where a person's text lives, and a cell's pixels cannot
//! be indexed (the test face's `#` does not sit inside its 10-px cell). The
//! pixels are proved in `tests/syntax_pixels.rs`; this file proves the **text**,
//! which is the thing the pixels are a picture of.

use emuterra_ui::app::TerminalApp;

/// The number of columns the pane has.
const COLUMNS: u16 = 80;

/// The number of rows the pane has.
const ROWS: u16 = 24;

/// The bundled test face.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// An application with one local pane.
fn an_app() -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    let session = emuterra_ui::session::Session::spawn_local(COLUMNS, ROWS).expect("a local shell");
    TerminalApp::with_session(
        "text",
        session,
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        60,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
}

/// The rows of the pane's grid, without the trailing blanks.
fn rows(app: &TerminalApp) -> Vec<String> {
    let snapshot = app.pane_snapshot(0).expect("the pane is there");
    snapshot
        .lines
        .iter()
        .map(|l| l.text().trim_end().to_string())
        .collect()
}

/// **Every line of the text starts at the left margin.**
///
/// The claim is about the **second** line: the first one is skipped by the
/// highlighter (`terminal.syntax_skip_first_line`), and the text is written
/// after a newline, so the first line of the text lands on row 1 and the
/// second on row 2 — and row 2 must start at column 0.
#[test]
fn every_line_of_the_injected_text_starts_at_the_left_margin() {
    let mut app = an_app().with_typed_text("error: connection refused\nwarning: unknown host");
    assert!(app.apply_pending_text(), "the text was not written");
    let rows = rows(&app);
    assert_eq!(
        rows[1], "error: connection refused",
        "the first line of the text"
    );
    assert_eq!(
        rows[2], "warning: unknown host",
        "the second line must start at the left margin: a line feed on its own \\
         leaves the column where it was, and the lines of a program start at \\
         column 0"
    );
}

/// **The spaces inside a line are still there after a resize.**
///
/// The window resizes every time it opens, and the reflow used to take the
/// space at a wrap point out of the text. This is the same claim as
/// `crates/emuterra-termcore/tests/reflow.rs` makes about the grid, asked
/// through the window's own path — because the window is what a person sees.
#[test]
fn the_spaces_of_the_injected_text_survive_a_resize() {
    let mut app = an_app().with_typed_text("error: connection refused, retrying");
    assert!(app.apply_pending_text(), "the text was not written");
    // The pane's grid, resized the way the window resizes it when it opens.
    app.active_session_mut()
        .expect("a pane with a session")
        .terminal_mut()
        .resize(COLUMNS, ROWS);
    let rows = rows(&app);
    assert_eq!(
        rows[1], "error: connection refused, retrying",
        "the spaces of the line are the text a person reads"
    );
}

/// **A text that already carries CRLF is not given a second carriage return.**
///
/// `ONLCR` is a translation of a **line feed**, and a text that already has the
/// carriage returns has been through it. Translating twice would leave a
/// carriage return in the middle of the line, and that eats the text before
/// it.
#[test]
fn a_text_that_already_has_carriage_returns_is_left_alone() {
    let mut app = an_app().with_typed_text("error: connection refused\r\nwarning: unknown host");
    assert!(app.apply_pending_text(), "the text was not written");
    let rows = rows(&app);
    assert_eq!(rows[1], "error: connection refused", "the first line");
    assert_eq!(rows[2], "warning: unknown host", "the second line");
}

// ─────────────────────────────────────────────────────────────────────────────
// The frame the window shows while a program redraws (DEC mode `2026`)
// ─────────────────────────────────────────────────────────────────────────────

/// Writes bytes into the pane's terminal, the way a program writes them.
fn write(app: &mut TerminalApp, bytes: &[u8]) {
    app.active_session_mut()
        .expect("a pane with a session")
        .terminal_mut()
        .advance(bytes);
}

/// The rows the window **draws** — the drawer's own source of snapshots.
fn drawn_rows(app: &TerminalApp) -> Vec<String> {
    let drawings = app.pane_drawings((816, 639));
    let drawing = drawings.first().expect("the pane is drawn");
    drawing
        .snapshot
        .lines
        .iter()
        .map(|l| l.text().trim_end().to_string())
        .collect()
}

/// **The window holds the frame while a program asks for synchronised
/// output.**
///
/// A program that redraws the whole screen — a `vim`, an `htop` — writes it in
/// pieces, and a window that showed every piece would flicker. DEC mode
/// `2026` says: between the set and the reset, do not show the intermediate
/// frames.
///
/// The claim is about the **window**: the frame it draws is the one from
/// before the redraw, while the grid behind it already holds what the program
/// wrote. The terminal's own half is proved in
/// `crates/emuterra-termcore/tests/modes.rs`.
#[test]
fn the_window_holds_the_frame_while_a_program_asks_for_synchronised_output() {
    let mut app = an_app();
    write(&mut app, b"before\r\n");
    write(&mut app, b"\x1b[?2026h");
    write(&mut app, b"after\r\n");

    assert!(
        rows(&app).iter().any(|row| row.contains("after")),
        "the live grid holds what the program wrote"
    );
    let drawn = drawn_rows(&app);
    assert!(
        !drawn.iter().any(|row| row.contains("after")),
        "the window drew the new frame although the program asked for synchronised output: \
         {drawn:?}"
    );

    // The reset ends the hold, and the new frame is drawn.
    write(&mut app, b"\x1b[?2026l");
    let drawn = drawn_rows(&app);
    assert!(
        drawn.iter().any(|row| row.contains("after")),
        "the window still draws the old frame after the program said it was done: {drawn:?}"
    );
}
