//! The IPC's **bounded work**.
//!
//! # What is proved here
//!
//! The IPC path runs on the **window's tick**, so what it reads and how much
//! of it it reads is the window's frame time. Two bounds were missing:
//!
//! * a **read** of the output took the number of lines the caller asked for
//!   — a caller that asked for a million lines made the window read a million
//!   lines — and the answer did not say that it had been cut;
//! * a **search** that matched **nothing** walked the whole history, line by
//!   line, because only the **answer** was bounded and not the **work**.
//!
//! Both are bounded now, and both **say so**: `truncated` is the word the
//! reader needs, and a reader that is told the answer is short does not
//! conclude that a file is missing.
//!
//! # What is *not* proved here
//!
//! No host is contacted and no socket is bound: the window's own seams are
//! read, which is where the work happens.

use emuterra_ui::app::TerminalApp;

/// A window with a **placeholder** session — no shell, no host, no socket.
fn an_app() -> TerminalApp {
    an_app_with(80)
}

/// A window whose session is `cols` columns wide.
///
/// A wide session is what makes the **bytes** of a line the thing the bound
/// bites on: a line of a thousand columns is a thousand bytes, and a line of
/// eighty is eighty.
fn an_app_with(cols: u16) -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    TerminalApp::with_session(
        "emuterra",
        emuterra_ui::session::Session::placeholder(cols, 24),
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
}

/// The id of the window's **active** pane — the session the IPC names.
fn active_session(app: &TerminalApp) -> String {
    let index = app.active_pane_index().expect("the window has a pane");
    let id = app.pane_id(index).expect("the pane has an id");
    id.get().to_string()
}

/// Prints `lines` numbered lines into the active session.
fn print_lines(app: &mut TerminalApp, lines: u32) {
    let session = app.active_session_mut().expect("the window has a session");
    let mut bytes = Vec::new();
    for line in 0..lines {
        bytes.extend_from_slice(format!("LINE-{line}\r\n").as_bytes());
    }
    session.terminal_mut().advance(&bytes);
}

/// **A read of the output is bounded, and says that it was cut.**
///
/// The number of lines a caller asks for is the caller's number, and the read
/// is bounded anyway: the answer carries at most
/// [`READ_OUTPUT_MAX_LINES`](emuterra_ui::app::READ_OUTPUT_MAX_LINES) lines
/// and says that it was cut.
#[test]
fn a_read_of_more_lines_than_the_bound_is_cut_and_says_so() {
    let mut app = an_app();
    print_lines(&mut app, 30_000);
    let session = active_session(&app);

    let (text, _inspected, truncated) = app
        .output_tail_read(&session, 1_000_000)
        .expect("the tail of the session");

    assert!(
        truncated,
        "a read that was bounded says so — the reader must not believe it \
         saw the whole tail"
    );
    let lines = text.lines().count();
    assert!(
        lines <= emuterra_ui::app::READ_OUTPUT_MAX_LINES,
        "the read answered {lines} lines — the bound is {}",
        emuterra_ui::app::READ_OUTPUT_MAX_LINES
    );
}

/// **A read of very long lines is bounded by the bytes too.**
///
/// The count of lines does not bound the answer: one line of a log can be a
/// megabyte long. The bytes are bounded as well, and the answer says that it
/// was cut.
#[test]
fn a_read_of_very_long_lines_is_cut_by_the_bytes() {
    let mut app = an_app_with(1_000);
    {
        let session = app.active_session_mut().expect("the window has a session");
        let mut bytes = Vec::new();
        for line in 0..40u32 {
            let long = format!("LONG-{line}-{}", "X".repeat(60_000));
            bytes.extend_from_slice(format!("{long}\r\n").as_bytes());
        }
        session.terminal_mut().advance(&bytes);
    }
    let session = active_session(&app);

    let (text, _inspected, truncated) = app
        .output_tail_read(&session, 100_000)
        .expect("the tail of the session");

    assert!(truncated, "a read that was bounded by the bytes says so");
    assert!(
        text.len() <= emuterra_ui::app::READ_OUTPUT_MAX_BYTES + 1024,
        "the read answered {} bytes — the bound is {}",
        text.len(),
        emuterra_ui::app::READ_OUTPUT_MAX_BYTES
    );
}

/// **A search that matches nothing is bounded, and says that it was cut.**
///
/// The answer's own bounds said nothing about the **work**: a query that
/// matched nothing walked the whole history, line by line, and the walk was
/// the window's frame time. The scan is bounded now, and a search that was
/// cut says so.
#[test]
fn a_search_that_matches_nothing_is_bounded_and_says_so() {
    let mut app = an_app();
    print_lines(&mut app, 30_000);
    let session = active_session(&app);

    let (matches, truncated) = app
        .search_output_read(&session, "no-such-needle")
        .expect("the search of the session");

    assert!(matches.is_empty(), "there is no such needle in the output");
    assert!(
        truncated,
        "the scan was bounded and the answer says so — a reader must not \
         conclude that the text is not there"
    );
}

/// **A search that matches is bounded by the bytes, and says that it was cut.**
///
/// The same bound as the answer's own: a match of a megabyte is not an
/// answer.
#[test]
fn a_search_of_very_long_lines_is_cut_by_the_bytes() {
    let mut app = an_app_with(1_000);
    {
        let session = app.active_session_mut().expect("the window has a session");
        let mut bytes = Vec::new();
        for line in 0..200u32 {
            let long = format!("HIT-{line}-{}", "X".repeat(990));
            bytes.extend_from_slice(format!("{long}\r\n").as_bytes());
        }
        session.terminal_mut().advance(&bytes);
    }
    let session = active_session(&app);

    let (matches, truncated) = app
        .search_output_read(&session, "hit-")
        .expect("the search of the session");

    assert!(!matches.is_empty(), "the needle is in the output");
    assert!(truncated, "the answer was cut and says so");
    assert!(
        matches.len() <= emuterra_ui::app::SEARCH_OUTPUT_MAX_LINES,
        "the answer carries {} lines — the bound is {}",
        matches.len(),
        emuterra_ui::app::SEARCH_OUTPUT_MAX_LINES
    );
}
