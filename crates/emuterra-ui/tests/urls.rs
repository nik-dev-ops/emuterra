//! **URLs in the terminal**.
//!
//! *"URLs underlined by default, Ctrl+click opens"*. This file is the proof of
//! the second one, and of the two things around it: the pointer's **hand** over
//! a URL and the URL on the **status strip**.
//!
//! ## What is proved here
//!
//! * **Detection** — the URL under the pointer is found, and it is the whole
//!   URL.
//! * **The wrap** — a URL a program printed across the end of a row is
//!   **one** URL, and the whole of it opens.
//! * **The modifier rule** — a `Ctrl`+click opens it, a **plain click does
//!   not**, and `terminal.url_open_modifier = none` opens **nothing at all**.
//! * **The door** — the test's own opener records what it was asked to open,
//!   and **nothing is ever launched**: the window's default opener refuses.
//!
//! ## Why the grid and not the pixels
//!
//! Because the grid is where a person's text lives, and a cell's pixels cannot
//! be indexed (the test face's `#` does not sit inside its 10-px cell). The
//! underline is proved in `tests/syntax_pixels.rs`; this file proves the
//! **text**, which is the thing the pixels are a picture of.

use std::sync::{Arc, Mutex};

use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::splitter::PointerIcon;
use emuterra_ui::urls::{UrlOpenModifier, UrlOpener};

/// The window the tests lay out against.
const SIZE: (u32, u32) = (1400, 900);

/// The grid the pane has.
const COLUMNS: u16 = 80;
const ROWS: u16 = 24;

/// The opener the tests install: it **records** and launches nothing.
#[derive(Default)]
struct Recorder {
    opened: Mutex<Vec<String>>,
}

impl UrlOpener for Recorder {
    fn open(&self, url: &str) -> Result<(), String> {
        self.opened.lock().expect("the lock").push(url.to_string());
        Ok(())
    }
}

impl Recorder {
    fn opened(&self) -> Vec<String> {
        self.opened.lock().expect("the lock").clone()
    }
}

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn metrics() -> emuterra_termgpu::RenderMetrics {
    emuterra_termgpu::RenderMetrics::from_settings(&emuterra_session::Settings::default())
}

/// An application with one local pane, the recorder installed.
fn an_app() -> (TerminalApp, Arc<Recorder>) {
    let settings = emuterra_session::Settings::default();
    let recorder = Arc::new(Recorder::default());
    let app = TerminalApp::with_session(
        "emuterra",
        emuterra_ui::session::Session::spawn_local(COLUMNS, ROWS).expect("a local shell"),
        metrics(),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        60,
        ChromeConfig::from_settings(&settings),
    )
    .with_url_rules(UrlOpenModifier::Ctrl, true)
    .with_url_opener(recorder.clone());
    (app, recorder)
}

/// The cell of the pane's grid that holds `needle`, as `(row, column)`.
///
/// The **grid's** own answer and not a number written down here: the shell
/// prints a prompt of its own, so the row the text lands on is not a fact a
/// test may assume.
fn cell_of(app: &TerminalApp, needle: &str) -> (u16, u16) {
    let snapshot = app.pane_snapshot(0).expect("the pane is there");
    for (row, line) in snapshot.lines.iter().enumerate() {
        let text = line.text();
        if let Some(col) = text.find(needle) {
            return (row as u16, col as u16);
        }
    }
    panic!("no `{needle}` in the grid");
}

/// The window pixel of a cell of the grid.
fn pixel_of(app: &TerminalApp, (row, col): (u16, u16)) -> (f32, f32) {
    pixel_of_at(app, SIZE, (row, col))
}

/// The window pixel of a cell of the grid, in a window of `size`.
fn pixel_of_at(app: &TerminalApp, size: (u32, u32), (row, col): (u16, u16)) -> (f32, f32) {
    let l = app.layout_for(size);
    let m = metrics();
    (
        l.terminal.x + col as f32 * m.cell_width + m.cell_width / 2.0,
        l.terminal.y + row as f32 * m.cell_height + m.cell_height / 2.0,
    )
}

/// The application with `text` in its pane, the hits refreshed and the pointer
/// over the cell that holds `needle`.
fn an_app_pointing_at(text: &str, needle: &str) -> (TerminalApp, Arc<Recorder>, (f32, f32)) {
    let (app, recorder) = an_app();
    let mut app = app.with_typed_text(text);
    app.apply_pending_text();
    app.refresh_hits(SIZE);
    let cell = cell_of(&app, needle);
    let (x, y) = pixel_of(&app, cell);
    app.on_pointer_moved(x, y);
    (app, recorder, (x, y))
}

#[test]
fn the_pointer_over_a_url_finds_the_whole_url() {
    let (app, _rec, _at) = an_app_pointing_at("see https://example.com/a for more", "https://");
    assert_eq!(
        app.hover_url(),
        Some("https://example.com/a"),
        "the URL under the pointer is the whole URL"
    );
}

#[test]
fn the_pointer_over_a_url_becomes_a_hand() {
    let (app, _rec, _at) = an_app_pointing_at("see https://example.com/a for more", "https://");
    assert_eq!(
        app.pointer_shape(),
        PointerIcon::Hand,
        "a URL is the one thing in the terminal the pointer acts on"
    );
}

#[test]
fn the_status_bar_shows_the_url_under_the_pointer() {
    let (app, _rec, _at) = an_app_pointing_at("see https://example.com/a for more", "https://");
    let strip = app.status_strip("12:00");
    let (_left, right) = emuterra_ui::chrome::bottom_bar_texts(&strip);
    assert!(
        right.iter().any(|t| t == "https://example.com/a"),
        "the bar says the URL: {right:?}"
    );
}

#[test]
fn a_ctrl_click_opens_the_url() {
    let (mut app, recorder, at) =
        an_app_pointing_at("see https://example.com/a for more", "https://");
    app.set_mods(winit::keyboard::ModifiersState::CONTROL);
    app.click_at(at.0, at.1);
    assert_eq!(recorder.opened(), vec!["https://example.com/a".to_string()]);
}

#[test]
fn a_plain_click_opens_nothing() {
    let (mut app, recorder, at) =
        an_app_pointing_at("see https://example.com/a for more", "https://");
    app.set_mods(winit::keyboard::ModifiersState::empty());
    app.click_at(at.0, at.1);
    assert!(
        recorder.opened().is_empty(),
        "a plain click is a selection, not an opening"
    );
}

#[test]
fn the_modifier_none_opens_nothing_even_with_the_key_held() {
    let (mut app, recorder, at) =
        an_app_pointing_at("see https://example.com/a for more", "https://");
    app.set_mods(winit::keyboard::ModifiersState::CONTROL);
    app = app.with_url_rules(UrlOpenModifier::None, true);
    assert_eq!(
        app.url_modifier(),
        UrlOpenModifier::None,
        "the window knows which modifier it was given"
    );
    app.click_at(at.0, at.1);
    assert!(
        recorder.opened().is_empty(),
        "`none` means never, and not \"no modifier\""
    );
}

#[test]
fn a_url_that_wraps_across_two_rows_opens_whole() {
    // A URL longer than the pane's width, so the program printed it across the
    // end of a row: the **first** row holds the head of it and the second row
    // holds the tail, and the pointer is over the tail.
    let url = format!(
        "https://example.com/{}/second-row-part/and/more",
        "a".repeat(60)
    );
    let (mut app, recorder, _at) = an_app_pointing_at(&url, "second-row-part");
    assert_eq!(
        app.hover_url(),
        Some(url.as_str()),
        "the URL under the pointer is the whole URL, across the wrap"
    );
    app.set_mods(winit::keyboard::ModifiersState::CONTROL);
    let (x, y) = pixel_of(&app, cell_of(&app, "second-row-part"));
    app.click_at(x, y);
    assert_eq!(
        recorder.opened(),
        vec![url.clone()],
        "the whole URL opens, and not the half that is on the screen"
    );
}

/// The **underline** keeps the punctuation of the sentence and the **opened**
/// URL does not.
///
/// The URL the operating system is given is trimmed, because
/// `http://example.com/x).` is not a URL anybody meant to open.
#[test]
fn the_underlined_url_keeps_the_sentences_punctuation_and_the_opened_one_does_not() {
    let (mut app, recorder, at) = an_app_pointing_at("see http://example.com/x).", "http://");
    assert_eq!(
        app.hover_url(),
        Some("http://example.com/x)."),
        "the punctuation of the sentence is part of the URL"
    );
    app.set_mods(winit::keyboard::ModifiersState::CONTROL);
    app.click_at(at.0, at.1);
    assert_eq!(
        recorder.opened(),
        vec!["http://example.com/x".to_string()],
        "and the operating system is given the URL without the sentence's punctuation"
    );
}

#[test]
fn a_pointer_over_ordinary_text_is_not_a_hand_and_opens_nothing() {
    let (mut app, recorder, at) = an_app_pointing_at("just some words here", "words");
    assert_eq!(app.hover_url(), None);
    assert_eq!(app.pointer_shape(), PointerIcon::Default);
    app.set_mods(winit::keyboard::ModifiersState::CONTROL);
    app.click_at(at.0, at.1);
    assert!(recorder.opened().is_empty());
}

/// The window the **long** URL is laid out against: wide enough for the pane's
/// 300 columns to be on the screen.
const WIDE: (u32, u32) = (4000, 900);
/// The pane of the long-URL test: 300 columns, so a 2100-character URL fits on
/// the screen at all.
const WIDE_COLUMNS: u16 = 300;

/// The **Underline slot** spans of the app's pane, if it has any.
fn underline_spans(app: &mut TerminalApp) -> Vec<emuterra_termcore::syntax::Span> {
    let snapshot = app.pane_snapshot(0).expect("the pane is there");
    let spans = app
        .syntax_spans(0, &snapshot)
        .expect("the standard definition has a highlighter");
    spans
        .into_iter()
        .flatten()
        .filter(|s| s.slot == emuterra_termcore::syntax::Slot::Underline)
        .collect()
}

/// The underline is the **Underline slot**, and `terminal.url_underline` is
/// what turns it off — the words the definition colours are still coloured.
#[test]
fn the_key_turns_the_underline_off_and_nothing_else() {
    let (app, _rec) = an_app();
    let mut app = app
        .with_typed_text("see https://example.com/a for more")
        .set_syntax(
            emuterra_ui::syntax::Definition::by_name("standard").expect("the preset"),
            emuterra_termcore::syntax::HighlightOptions::default(),
        );
    app.apply_pending_text();
    assert!(
        !underline_spans(&mut app).is_empty(),
        "the URLs are underlined by default"
    );

    // And with the key off, the Underline slot is gone.
    let (app, _rec) = an_app();
    let mut app = app
        .with_typed_text("see https://example.com/a for more")
        .set_syntax(
            emuterra_ui::syntax::Definition::by_name("standard").expect("the preset"),
            emuterra_termcore::syntax::HighlightOptions::default(),
        )
        .with_url_rules(UrlOpenModifier::Ctrl, false);
    app.apply_pending_text();
    assert!(
        underline_spans(&mut app).is_empty(),
        "`terminal.url_underline = false` removes the underline"
    );
}

#[test]
fn a_url_longer_than_the_bound_is_refused_with_a_note() {
    let settings = emuterra_session::Settings::default();
    let recorder = Arc::new(Recorder::default());
    let url = format!("https://example.com/{}", "a".repeat(2100));
    let mut app = TerminalApp::with_session(
        "emuterra",
        emuterra_ui::session::Session::spawn_local(WIDE_COLUMNS, ROWS).expect("a local shell"),
        metrics(),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        60,
        ChromeConfig::from_settings(&settings),
    )
    .with_url_rules(UrlOpenModifier::Ctrl, true)
    .with_url_opener(recorder.clone())
    .with_typed_text(&url);
    app.apply_pending_text();
    app.refresh_hits(WIDE);
    let (x, y) = pixel_of_at(&app, WIDE, cell_of(&app, "https://"));
    app.on_pointer_moved(x, y);
    assert_eq!(
        app.hover_url(),
        Some(url.as_str()),
        "the URL is found, and it is too long to open"
    );
    app.set_mods(winit::keyboard::ModifiersState::CONTROL);
    app.click_at(x, y);
    assert!(
        recorder.opened().is_empty(),
        "a URL that is too long is not handed to the operating system"
    );
    assert!(
        app.shown_note().contains("limit"),
        "and the note says why: {:?}",
        app.shown_note()
    );
}
