//! The **click-to-caret** migration.
//!
//! ## The four surfaces this file is for
//!
//! The window has one gesture model — [`emuterra_ui::field`]'s `press` and
//! `boundary_at_x` — and four surfaces that had not joined it:
//!
//! * the **Help page's** search: a `String` with no caret at all, and the
//!   editing keys swallowed by `PageKey::Take`;
//! * the **scrollback search's** needle: a caret drawn after the last shown
//!   character, and **no hit target** — a click on the needle fell through to
//!   the terminal behind the bar;
//! * the property sheet's **Tags** box: a row whose own `Field` the caret
//!   logic did not know about, so a double click selected the word under the
//!   *keyboard's* caret and not the one under the pointer;
//! * the **sidebar's** host filter: a `Field` whose text was never painted,
//!   so a person typed and saw nothing appear.
//!
//! ## How the claims are made
//!
//! Every click goes through the window's **own** hit map and its **own**
//! press handler, the way `path_field_caret.rs` does: a test that called a
//! private helper would pass while the window's own path was broken. The
//! carets are asserted at a **measured x** — the width of the text before
//! them, in the window's own face — and not at a number copied out of the
//! implementation.

use std::io;

use emuterra_session::Settings;
use emuterra_ui::app::{Bindings, TerminalApp};
use emuterra_ui::chrome::{self, ChromeConfig, Hit};
use emuterra_ui::field::Field;
use emuterra_ui::modal::{Modal, ModalRow};
use emuterra_ui::session::Session;

/// The window's size in the tests.
const SIZE: (u32, u32) = (1200, 800);

/// A transport that keeps every byte the window writes to the program.
///
/// No shell and no process: the fields under test are the window's own, and a
/// test that started a shell would be a test that could fail for a reason that
/// has nothing to do with the caret.
struct Recorder;

impl emuterra_ui::transport::Transport for Recorder {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::from(io::ErrorKind::WouldBlock))
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        Ok(bytes.len())
    }

    fn resize(&mut self, _cols: u16, _rows: u16) -> io::Result<()> {
        Ok(())
    }

    fn child_status(&mut self) -> io::Result<Option<emuterra_ui::transport::TransportExit>> {
        Ok(None)
    }

    fn fault(&mut self) -> Option<String> {
        None
    }

    fn is_remote(&self) -> bool {
        false
    }
}

/// The face the chrome's labels are measured with.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// The same face, held for the whole test binary.
///
/// A `Measurer` borrows the face, and a measurer built from `&a_font()` borrows a
/// temporary that dies at the end of the statement — the six `E0716`s this file
/// had when it was first compiled as a module of the `model` group. One `OnceLock`
/// and the borrow is `'static`, so a test measures with the same bytes every other
/// surface in this group measures with, and no site has to carry a local.
fn face() -> &'static fontdue::Font {
    static FONT: std::sync::OnceLock<fontdue::Font> = std::sync::OnceLock::new();
    FONT.get_or_init(a_font)
}

/// The window's own configuration.
fn a_config() -> ChromeConfig {
    ChromeConfig::from_settings(&Settings::default())
}

/// A window with the schema's own settings and **no** session tree.
fn a_window() -> TerminalApp {
    let settings = Settings::default();
    let config = emuterra_ui::session::config_from_settings(
        &settings,
        &emuterra_session::paths::Paths::resolve(),
    );
    let session = Session::from_transport_with_config(Box::new(Recorder), 80, 24, config);
    TerminalApp::with_session(
        "click-to-caret",
        session,
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        a_config(),
    )
    .with_tree(Vec::new(), "hosts".to_string())
}

/// A typed character, as the window's own key table says it.
fn typed(c: char) -> emuterra_termcore::Key {
    emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Char(c),
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// A named key, as the window's own key table says it.
fn named(code: emuterra_termcore::KeyCode) -> emuterra_termcore::Key {
    emuterra_termcore::Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

// ── 1. the Help page's search ──────────────────────────────────────────────

/// The Help page's **search text**'s left edge, from the page's own layout.
///
/// The layout is measured with the **window's own** face and configuration,
/// so the x a test aims a click at is the x the painter draws the text at.
fn help_search_text_x(app: &TerminalApp) -> (f32, f32) {
    let view = app.help_page_model().expect("the Help page is showing");
    let cfg = a_config();
    let l = chrome::layout(SIZE, &cfg);
    let m = chrome::Measurer::new(face(), cfg.font_px);
    let layout = chrome::help_page_layout(l.terminal, &cfg, &m, &view);
    (
        layout.search_text.x,
        layout.search_text.y + layout.search_text.h / 2.0,
    )
}

/// The Help page's query, as the window's own model holds it.
///
/// Owned and not borrowed: `help_page_model` answers with the page's **view**, a
/// value, so a `&Field` out of it would be a reference to a temporary.
fn help_query(app: &TerminalApp) -> Field {
    app.help_page_model()
        .expect("the Help page is showing")
        .query
}

/// A click in the **Help page's search** puts the caret where the pointer is.
///
/// The three clicks are the three a person makes: the **start**, the
/// **middle** and the **end** of the value.
#[test]
fn a_click_in_the_help_search_puts_the_caret_where_the_pointer_is() {
    let mut app = a_window();
    app.show_help_page();
    for c in "new tab".chars() {
        app.press(typed(c));
    }
    app.refresh_hits(SIZE);
    let (origin, y) = help_search_text_x(&app);
    let m = chrome::Measurer::new(face(), a_config().font_px);

    // The **start**.
    app.window_click((origin, y));
    assert_eq!(
        help_query(&app).caret(),
        0,
        "the click at the start put the caret at {}",
        help_query(&app).caret()
    );

    // The **middle**.
    app.window_click((origin + m.width("new"), y));
    assert_eq!(
        help_query(&app).caret(),
        3,
        "the click in the middle put the caret at {}",
        help_query(&app).caret()
    );

    // The **end**.
    app.window_click((origin + m.width("new tab"), y));
    assert_eq!(
        help_query(&app).caret(),
        7,
        "the click at the end put the caret at {}",
        help_query(&app).caret()
    );
}

/// The Help page's **editing keys** move the caret, and `Backspace` deletes
/// the character **before** it.
#[test]
fn the_help_search_keys_move_the_caret_and_backspace_deletes_before_it() {
    let mut app = a_window();
    app.show_help_page();
    for c in "abc".chars() {
        app.press(typed(c));
    }
    assert_eq!(help_query(&app).value(), "abc", "the typed characters");

    // `Home` puts the caret at the **start**.
    app.press(named(emuterra_termcore::KeyCode::Home));
    assert_eq!(help_query(&app).caret(), 0, "Home did not go to the start");

    // `Right` moves it one character on.
    app.press(named(emuterra_termcore::KeyCode::Right));
    assert_eq!(help_query(&app).caret(), 1, "Right did not move the caret");

    // `Backspace` deletes the character **before** the caret — the `a`.
    app.press(named(emuterra_termcore::KeyCode::Backspace));
    assert_eq!(
        help_query(&app).value(),
        "bc",
        "Backspace deleted the wrong character"
    );
    assert_eq!(help_query(&app).caret(), 0, "Backspace left the caret");

    // `End` puts the caret at the **end**.
    app.press(named(emuterra_termcore::KeyCode::End));
    assert_eq!(help_query(&app).caret(), 2, "End did not go to the end");

    // `Left` moves it back one character, and `Delete` removes the character
    // **at** it — the `c`. `Delete` is a forward delete; `Backspace` above is the
    // backward one, and the two are not the same key.
    app.press(named(emuterra_termcore::KeyCode::Left));
    app.press(named(emuterra_termcore::KeyCode::Delete));
    assert_eq!(
        help_query(&app).value(),
        "b",
        "Delete deleted the wrong character"
    );
    assert_eq!(help_query(&app).caret(), 1, "Delete moved the caret");
}

/// The Help page's **own filter rules** survive the caret, and the caret survives
/// a click in the middle of the value.
///
/// An empty query shows every row — the search is a filter over
/// the list of shortcuts and not a list of its own hits — and a query that
/// narrows the list does not move the caret the person placed. The two claims are
/// one test because they are the same row: a search that resets the caret every
/// time the tree under it changes is a search you cannot edit in place.
#[test]
fn the_help_search_filters_without_losing_the_caret() {
    let mut app = a_window();
    app.show_help_page();
    let all = app
        .help_page_model()
        .expect("the Help page is showing")
        .rows
        .len();
    assert!(all > 0, "the page lists shortcuts for the filter to narrow");

    for c in "new tab".chars() {
        app.press(typed(c));
    }
    let page = app.help_page_model().expect("the page");
    assert!(!page.rows.is_empty(), "the query shows the rows it matches");
    assert!(
        page.rows.len() <= all,
        "and the list is narrowed, not replaced"
    );
    assert_eq!(
        page.query.caret(),
        "new tab".chars().count(),
        "typing leaves the caret at the end"
    );

    // A click **inside** the value moves the caret and changes nothing else: a
    // caret is a position, not an edit.
    app.refresh_hits(SIZE);
    let (x, y) = help_search_text_x(&app);
    let m = chrome::Measurer::new(face(), a_config().font_px);
    app.click_at(x + m.width("new "), y);
    let after = app.help_page_model().expect("the page");
    assert_eq!(
        after.query.value(),
        "new tab",
        "the click did not change the query"
    );
    assert_eq!(
        after.query.caret(),
        "new ".chars().count(),
        "the click put the caret at the word it landed in"
    );
}

// ── 2. the scrollback search's needle ──────────────────────────────────────

/// The needle's **hit target**, from the window's own map.
///
/// The bar is drawn over the terminal band, and a click on the needle that
/// reached the terminal would type the person's pattern into their shell.
fn the_needle_is_a_target(app: &TerminalApp, x: f32, y: f32) -> Hit {
    app.hit_map().hit_test(x, y)
}

/// A click on the **needle** hits the needle and **not** the terminal.
#[test]
fn a_click_on_the_search_needle_hits_the_needle_and_not_the_terminal() {
    let mut app = a_window();
    app.toggle_search();
    app.search_field_mut().set_text("needle");
    let map = app.refresh_hits(SIZE);

    let cfg = a_config();
    let l = chrome::layout(SIZE, &cfg);
    let m = chrome::Measurer::new(face(), cfg.font_px);
    let bar = chrome::search_bar(&l, &cfg, &m, "needle", None).expect("the search bar is drawn");
    let inner = chrome::search_inner(bar);
    let slots = chrome::search_slots(inner, &cfg, &m, None);
    let x = slots.text_x + m.width("nee");
    let y = inner.y + inner.h / 2.0;

    // The map **has** a target for the needle.
    assert!(
        map.search_needle.is_some(),
        "the needle has no target: a click on it would reach the terminal"
    );
    // And the click **lands** on it, and not on the terminal behind the bar.
    assert_eq!(
        the_needle_is_a_target(&app, x, y),
        Hit::SearchNeedle,
        "the click on the needle did not land on the needle"
    );
    assert_ne!(
        the_needle_is_a_target(&app, x, y),
        Hit::Terminal,
        "the click on the needle reached the terminal"
    );
}

/// A click in the **needle** puts the caret where the pointer is — and the
/// needle itself is **unchanged**, because a caret in the middle must not
/// change what is found.
#[test]
fn a_click_in_the_search_needle_puts_the_caret_where_the_pointer_is() {
    let mut app = a_window();
    app.toggle_search();
    app.search_field_mut().set_text("needle");
    app.refresh_hits(SIZE);

    let cfg = a_config();
    let l = chrome::layout(SIZE, &cfg);
    let m = chrome::Measurer::new(face(), cfg.font_px);
    let bar = chrome::search_bar(&l, &cfg, &m, "needle", None).expect("the search bar is drawn");
    let inner = chrome::search_inner(bar);
    let slots = chrome::search_slots(inner, &cfg, &m, None);
    let y = inner.y + inner.h / 2.0;

    // The **middle**.
    app.window_click((slots.text_x + m.width("nee"), y));
    assert_eq!(
        app.search_field().caret(),
        3,
        "the click in the middle put the caret at {}",
        app.search_field().caret()
    );
    assert_eq!(
        app.search_field().value(),
        "needle",
        "the click changed the needle: a caret in the middle must not change what is found"
    );

    // The **end**.
    app.window_click((slots.text_x + m.width("needle"), y));
    assert_eq!(
        app.search_field().caret(),
        6,
        "the click at the end put the caret at {}",
        app.search_field().caret()
    );
}

/// The needle's **editing keys** move the caret, and `Backspace` deletes the
/// character **before** it.
#[test]
fn the_search_needle_keys_move_the_caret_and_backspace_deletes_before_it() {
    let mut app = a_window();
    app.toggle_search();
    app.search_field_mut().set_text("abc");

    app.press(named(emuterra_termcore::KeyCode::Home));
    assert_eq!(
        app.search_field().caret(),
        0,
        "Home did not go to the start"
    );
    app.press(named(emuterra_termcore::KeyCode::Right));
    assert_eq!(
        app.search_field().caret(),
        1,
        "Right did not move the caret"
    );
    app.press(named(emuterra_termcore::KeyCode::Backspace));
    assert_eq!(
        app.search_field().value(),
        "bc",
        "Backspace deleted the wrong character"
    );
    app.press(named(emuterra_termcore::KeyCode::End));
    assert_eq!(app.search_field().caret(), 2, "End did not go to the end");
    app.press(named(emuterra_termcore::KeyCode::Left));
    app.press(named(emuterra_termcore::KeyCode::Delete));
    assert_eq!(
        app.search_field().value(),
        "c",
        "Delete deleted the wrong character"
    );
}

// ── 3. the property sheet's Tags box ───────────────────────────────────────

/// The **Tags** row's own field, as the window's panel holds it.
fn tags_input(app: &TerminalApp) -> &Field {
    match app.modal_rows().first() {
        Some(ModalRow::Tags { input, .. }) => input,
        other => panic!("the panel's first row is not a tags row: {other:?}"),
    }
}

/// A click in the **Tags** box puts the caret where the pointer is.
///
/// The row's own `Field` is what the caret lives in, and the click has to
/// reach it: before this the row was not an input row for the caret's sake,
/// so a double click selected the word under the **keyboard's** caret and not
/// the one under the pointer.
#[test]
fn a_click_in_the_tags_box_puts_the_caret_where_the_pointer_is() {
    let mut app = a_window();
    app.open_modal(
        Modal::new(
            "Host details",
            vec![ModalRow::Tags {
                key: "tags".into(),
                label: "Tags".into(),
                tags: vec!["prod".into()],
                input: Field::default(),
            }],
        ),
        emuterra_ui::icons::IconId("host"),
    );
    // The person types into the box: the row's input is the field.
    app.press(typed('x'));
    app.press(typed('y'));
    assert_eq!(tags_input(&app).value(), "xy", "the typed characters");

    let map = app.refresh_hits(SIZE);
    let band = map
        .modal_buttons
        .iter()
        .find(|spot| spot.hit == Hit::ModalRow(0))
        .map(|spot| spot.band)
        .expect("the tags row is on screen");
    let origin = app
        .modal_input_origin(0)
        .expect("the tags row's text input has a place on the screen");
    let m = chrome::modal_measurer(
        &chrome::Measurer::new(face(), a_config().font_px),
        &a_config(),
    );
    let y = band.y + band.h / 2.0;

    // The **start** of the input.
    app.window_click((origin, y));
    assert_eq!(
        tags_input(&app).caret(),
        0,
        "the click at the start put the caret at {}",
        tags_input(&app).caret()
    );

    // The **middle** — the boundary between the `x` and the `y`.
    app.window_click((origin + m.width("x"), y));
    assert_eq!(
        tags_input(&app).caret(),
        1,
        "the click in the middle put the caret at {}",
        tags_input(&app).caret()
    );
    assert_eq!(
        tags_input(&app).value(),
        "xy",
        "the click changed the box's text"
    );
}

// ── 4. the sidebar's host filter ───────────────────────────────────────────

/// The sidebar's **filter row**, from the window's own layout.
fn filter_row() -> chrome::Band {
    let cfg = a_config();
    chrome::sidebar_filter_row(&chrome::layout(SIZE, &cfg), &cfg)
}

/// The **text** inside the filter's row — where the filter's first glyph is.
fn filter_text() -> chrome::Band {
    let cfg = a_config();
    chrome::sidebar_filter_text(&filter_row(), &cfg)
}

/// The sidebar's **filter** paints its text and its caret, and a click lands
/// the caret where the pointer is.
///
/// The defect this is for: the filter was a `Field` whose text was **never
/// painted** — a person typed and saw nothing appear — and it had **no** hit
/// target, so a click in its row fell through to the tree under it.
#[test]
fn the_sidebar_filter_paints_its_text_and_a_click_lands_the_caret() {
    let mut app = a_window();
    app.toggle_filter();
    app.filter_field_mut().set_text("web");
    let map = app.refresh_hits(SIZE);

    // The **text** is painted, in the filter's own row.
    let painted = app.paint_frame(SIZE);
    let row = filter_row();
    assert!(
        painted.labels.iter().any(|label| {
            label.text == "web"
                && label.x >= row.x
                && label.x < row.x + row.w
                && label.y >= row.y
                && label.y < row.y + row.h
        }),
        "the filter's text is not painted in its own row"
    );

    // The filter's row is a **target** of its own.
    let text = filter_text();
    let m = chrome::Measurer::new(face(), a_config().font_px);
    let x = text.x + m.width("we");
    let y = row.y + row.h / 2.0;
    assert!(
        map.sidebar_filter.is_some(),
        "the filter's row has no target: a click in it would reach the tree"
    );
    assert_eq!(
        map.hit_test(x, y),
        Hit::SidebarFilter,
        "the click in the filter's row did not land on the filter"
    );

    // And the click puts the caret **where the pointer is**.
    app.window_click((x, y));
    assert_eq!(
        app.filter_field().caret(),
        2,
        "the click put the caret at {}",
        app.filter_field().caret()
    );
    assert_eq!(
        app.filter_field().value(),
        "web",
        "the click changed the filter's text"
    );
}

// ── the sidebar's focus marks ─────────────────────────────────

/// A **long** needle scrolls, and the click lands on the character under the
/// pointer.
///
/// The bar drew the pattern's **head** and took the caret's characters out of that
/// string, so a long pattern had the bar at the end of the head — on the ellipsis —
/// while the character it edits was off the bar; and a click was resolved against
/// the whole pattern from the field's left edge, which is not where the drawn text
/// starts once the head is cut. The bar now draws the run around its caret, the
/// same window every other long-value field in the window uses.
#[test]
fn a_long_search_needle_scrolls_and_a_click_lands_on_the_character_under_the_pointer() {
    let pattern = format!(
        "^(?:GET|POST|PUT|DELETE) {}records/[0-9a-f]{{8}}.*$",
        "/api/v2/handover/[0-9]{{4}}/".repeat(5)
    );
    let mut app = a_window();
    app.toggle_search();
    app.search_field_mut().set_text(&pattern);
    app.refresh_hits(SIZE);

    let cfg = a_config();
    let l = chrome::layout(SIZE, &cfg);
    let m = chrome::Measurer::new(face(), cfg.font_px);
    let bar = chrome::search_bar(&l, &cfg, &m, &pattern, None).expect("the search bar is drawn");
    let inner = chrome::search_inner(bar);
    let slots = chrome::search_slots(inner, &cfg, &m, None);
    let window = chrome::needle_window(
        &m,
        app.search_field().value(),
        app.search_field().caret(),
        slots.field_w,
    );
    assert!(
        window.cut,
        "a pattern this long does not fit the bar: {window:?}"
    );
    assert!(
        window.start > 8,
        "the cut has to be more than a character deep, or the two rules answer the same \
         boundary and the test proves nothing: {window:?}"
    );
    assert!(
        pattern.ends_with(window.text.as_str()),
        "the bar shows the end of the pattern, where the caret is: {:?}",
        window.text
    );

    // The **painter** draws that window, at the place the click reads it from.
    let painted = app.paint_frame(SIZE);
    let drawn = painted
        .labels
        .iter()
        .find(|label| label.text == window.drawn)
        .expect("the bar draws the window the model cut");
    assert!(
        (drawn.x - slots.text_x).abs() < 0.01,
        "the pattern is drawn at {:.1} and the click is measured from {:.1}",
        drawn.x,
        slots.text_x
    );

    // A click on the **third character of what is on the bar** puts the caret at
    // that character of the pattern — not at the character with the same number
    // from the pattern's beginning, which is not on the screen.
    let shown: Vec<char> = window.text.chars().collect();
    let before: String = shown[..2].iter().collect();
    let at = shown[2];
    let text_x = window.text_x(slots.text_x, &|t| m.width(t));
    app.window_click((
        text_x + m.width(&before) + m.width(&at.to_string()) / 2.0,
        inner.y + inner.h / 2.0,
    ));
    assert_eq!(
        app.search_field().caret(),
        window.start + 3,
        "the click was on the {at:?} at character {}, and the caret went to {}",
        window.start + 2,
        app.search_field().caret()
    );
    assert_eq!(
        app.search_field().value(),
        pattern,
        "the click changed the needle: a caret in the middle must not change what is found"
    );
}

/// A **long** filter value scrolls, and the click lands on the character under the
/// pointer.
///
/// The box drew the value's head and took the caret's characters out of *that*
/// string — a count of the value's **characters** applied to an ellipsized copy
/// measured in **graphemes**, which is two units and two answers at once — and the
/// click was resolved against the whole value from the box's left edge. The box now
/// draws the run around its caret, in the field's own unit.
#[test]
fn a_long_sidebar_filter_scrolls_and_a_click_lands_on_the_character_under_the_pointer() {
    let value = "handover-notes-2026-11-08-production-database-cluster-member-07-eu-west-1-backup-restore-journal-archive-index";
    let mut app = a_window();
    app.toggle_filter();
    app.filter_field_mut().set_text(value);
    let map = app.refresh_hits(SIZE);
    let row = filter_row();
    let text = filter_text();
    assert!(
        map.sidebar_filter.is_some(),
        "the filter's row has no target: a click in it would reach the tree"
    );
    let cfg = a_config();
    let m = chrome::Measurer::new(face(), cfg.font_px);
    let window = chrome::sidebar_filter_window(
        &m,
        &cfg,
        &text,
        app.filter_field().value(),
        app.filter_field().caret(),
    );
    assert!(
        window.cut,
        "a filter this long does not fit the box: {window:?}"
    );
    assert!(
        window.start > 8,
        "the cut has to be more than a character deep, or the two rules answer the same \
         boundary and the test proves nothing: {window:?}"
    );
    assert!(
        value.ends_with(window.text.as_str()),
        "the box shows the end of the text, where the caret is: {:?}",
        window.text
    );

    let painted = app.paint_frame(SIZE);
    let drawn = painted
        .labels
        .iter()
        .find(|label| label.text == window.drawn && label.x >= row.x && label.x < row.x + row.w)
        .expect("the box draws the window the model cut");
    assert!(
        (drawn.x - text.x).abs() < 0.01,
        "the text is drawn at {:.1} and the click is measured from {:.1}",
        drawn.x,
        text.x
    );

    let shown: Vec<char> = window.text.chars().collect();
    let before: String = shown[..2].iter().collect();
    let at = shown[2];
    let text_x = window.text_x(text.x, &|t| m.width(t));
    app.window_click((
        text_x + m.width(&before) + m.width(&at.to_string()) / 2.0,
        row.y + row.h / 2.0,
    ));
    assert_eq!(
        app.filter_field().caret(),
        window.start + 3,
        "the click was on the {at:?} at character {}, and the caret went to {}",
        window.start + 2,
        app.filter_field().caret()
    );
    assert_eq!(
        app.filter_field().value(),
        value,
        "the click changed the filter: a caret in the middle must not narrow the list"
    );
}

/// The **focus ring** of the sidebar's **empty panel's** action is drawn
/// **outside** the action's own plate.
///
/// The ring used to be drawn **inside** it, and the action's label starts at
/// the plate's left edge — so the accent stroke ran through the first pixels
/// of the word.
#[test]
fn the_sidebar_empty_actions_focus_ring_is_outside_their_label() {
    let mut app = a_window();
    // The **Tools** tab is empty: its empty state has one action, and the
    // panel's keyboard can be on it. The tab is opened the way a person opens
    // it — a click on the side tab's own target.
    let tab = {
        let map = app.refresh_hits(SIZE);
        let spot = map
            .side_tabs
            .iter()
            .find(|spot| spot.hit == Hit::SideTab(emuterra_ui::chrome::SideTab::Tools))
            .expect("the Tools tab is on the strip");
        (
            spot.band.x + spot.band.w * 0.5,
            spot.band.y + spot.band.h * 0.5,
        )
    };
    app.click_at(tab.0, tab.1);
    assert_eq!(
        app.side_tab(),
        emuterra_ui::chrome::SideTab::Tools,
        "the panel the actions live in is open"
    );
    let painted = app.paint_frame(SIZE);
    // The compact Tools empty state is a **full-width
    // button**: its plate spans the panel and the label sits **inside** the
    // plate, inset clear of the rim. So a bordered rect may *contain* the label
    // — what must never happen is a rect's **rim** running through the label's
    // first pixels. The check is on the rim (`border` wide), not on the whole
    // rect: a plate whose left rim ends before the inset label is correct.
    for label in painted.labels.iter() {
        if !label.text.contains("tunnel") {
            continue;
        }
        for rect in painted.rects.iter() {
            if rect.border <= 0.0 {
                continue;
            }
            // Only a rim on the label's own line can cross it (the action's
            // plate sits on another line, at the same left margin).
            if rect.y >= label.y + label.px || rect.y + rect.h <= label.y {
                continue;
            }
            // A rim that **crosses** the label's first pixels is the defect.
            assert!(
                rect.x >= label.x + rect.border || rect.x + rect.border <= label.x,
                "the focus ring crosses the label {:?}: the ring is at {}..{} and the label starts at {}",
                label.text,
                rect.x,
                rect.x + rect.w,
                label.x
            );
        }
    }
}

// ── 5. a click on a field's **label** ────────────────────────────────────────

/// A click on the **label** of a modal field puts the caret at the **end** of
/// the value — the rule a browser follows when the label of an `<input>` is
/// clicked.
///
/// Before this the modal's fields kept their **own** caret when the click
/// landed left of the value, so a person who clicked the row's label saw the
/// field take the keyboard while the caret stayed exactly where it was — and the
/// next character went in the wrong place. The rule is now **one** function
/// (`Field::caret_after_click`), so the modal's fields, the session sheet's and
/// every other form-like surface answer it the same way.
#[test]
fn a_click_on_a_modal_fields_label_puts_the_caret_at_the_end() {
    let mut app = a_window();
    app.open_modal(
        Modal::new(
            "New session",
            vec![ModalRow::Input {
                key: "folder".into(),
                label: "Folder".into(),
                field: Field::with_text("test"),
            }],
        ),
        emuterra_ui::icons::IconId("host"),
    );
    let map = app.refresh_hits(SIZE);
    let band = map
        .modal_buttons
        .iter()
        .find(|spot| spot.hit == Hit::ModalRow(0))
        .map(|spot| spot.band)
        .expect("the row is on screen");
    let origin = app
        .modal_input_origin(0)
        .expect("the value has a place on the screen");
    assert!(
        band.x < origin,
        "the label is left of the value, which is the whole case"
    );

    // The click is on the **label**: inside the row, left of the value.
    app.click_at(band.x + 2.0, band.y + band.h / 2.0);

    let caret = match app.modal_rows().first() {
        Some(ModalRow::Input { field, .. }) => field.caret(),
        other => panic!("the panel still has its field: {other:?}"),
    };
    assert_eq!(
        caret,
        "test".chars().count(),
        "the caret went to the end of the value, so the next character continues it"
    );
}

/// A click **in the text** still puts the caret where it was clicked — the new
/// rule must not move the caret off the click.
#[test]
fn a_click_in_a_modal_fields_text_puts_the_caret_where_it_was_clicked() {
    let mut app = a_window();
    app.open_modal(
        Modal::new(
            "New session",
            vec![ModalRow::Input {
                key: "folder".into(),
                label: "Folder".into(),
                field: Field::with_text("test"),
            }],
        ),
        emuterra_ui::icons::IconId("host"),
    );
    let map = app.refresh_hits(SIZE);
    let band = map
        .modal_buttons
        .iter()
        .find(|spot| spot.hit == Hit::ModalRow(0))
        .map(|spot| spot.band)
        .expect("the row is on screen");
    let origin = app
        .modal_input_origin(0)
        .expect("the value has a place on the screen");
    let m = chrome::modal_measurer(
        &chrome::Measurer::new(face(), a_config().font_px),
        &a_config(),
    );

    // The click is on the **second** character: the caret belongs between the
    // `t` and the `e`.
    app.click_at(origin + m.width("t"), band.y + band.h / 2.0);

    let caret = match app.modal_rows().first() {
        Some(ModalRow::Input { field, .. }) => field.caret(),
        other => panic!("the panel still has its field: {other:?}"),
    };
    assert_eq!(caret, 1, "the caret is where the pointer was");
}

/// The rule is **one** function, and it says what a browser says.
#[test]
fn the_rule_is_one_function_and_it_puts_the_caret_at_the_end() {
    let m = chrome::modal_measurer(
        &chrome::Measurer::new(face(), a_config().font_px),
        &a_config(),
    );
    let field = Field::with_text("test");
    // A click **on** the text: the caret is the click's.
    assert_eq!(
        field.caret_after_click(10.0, 0.0, &|text| m.width(text)),
        1,
        "the click's own boundary"
    );
    // A click **left of** the text — the label's space: the caret is the end, so
    // the value is ready to be continued.
    assert_eq!(
        field.caret_after_click(-5.0, 0.0, &|text| m.width(text)),
        "test".chars().count(),
        "the end of the value"
    );
}

/// A panel with **one** text field holding `value`, and the keyboard in it.
///
/// The keyboard is given by a click on the row's **label**, which is also the
/// rule this file's other tests pin: the caret goes to the end of the value.
fn a_field_panel(value: &str) -> TerminalApp {
    let mut app = a_window();
    app.open_modal(
        Modal::new(
            "New session",
            vec![ModalRow::Input {
                key: "folder".into(),
                label: "Folder".into(),
                field: Field::with_text(value),
            }],
        ),
        emuterra_ui::icons::IconId("host"),
    );
    let band = modal_row_band(&mut app);
    app.click_at(band.x + 2.0, band.y + band.h / 2.0);
    app
}

/// The panel's first row, as the window's own hit map draws it.
fn modal_row_band(app: &mut TerminalApp) -> chrome::Band {
    app.refresh_hits(SIZE)
        .modal_buttons
        .iter()
        .find(|spot| spot.hit == Hit::ModalRow(0))
        .map(|spot| spot.band)
        .expect("the row is on screen")
}

/// A value **longer than its field** shows its end, and the caret stands clear of
/// the last glyph.
///
/// The row held a path of sixty characters in a field that shows about forty. The
/// painter drew the value's **head** with an ellipsis where the rest was, and put
/// the bar after the text that fit — clamped to the field's right edge.
#[test]
fn a_long_value_in_a_modal_field_shows_its_end_and_the_caret_clears_it() {
    let value = "C:/Users/tester/Documents/git/handover-notes-2026-11-08.txt";
    let mut app = a_field_panel(value);
    let (value_x, window) = app
        .modal_input_window(0)
        .expect("the row is drawn, and it is an input row");
    assert!(
        window.cut,
        "a value of {} characters does not fit the field, so its window is cut: {window:?}",
        value.chars().count()
    );
    // The window is the value's **tail**: what a person reads, and what the caret
    // is next to.
    assert!(
        value.ends_with(&window.text),
        "the window is not the end of the value: {:?}",
        window.text
    );

    let painted = app.paint_frame(SIZE);
    let band = modal_row_band(&mut app);
    let m = chrome::modal_measurer(
        &chrome::Measurer::new(face(), a_config().font_px),
        &a_config(),
    );
    let label = painted
        .labels
        .iter()
        .find(|l| l.text == window.drawn && l.x >= band.x && l.x < band.x + band.w)
        .expect("the painter draws the window the model cut");
    // …and it draws it **where the model says the value begins**: the painter and
    // the click read the same two numbers, which is the whole reason the window is
    // one function and not a copy of the arithmetic.
    assert!(
        (label.x - value_x).abs() < 0.01,
        "the value is drawn at {:.1} and the click is measured from {:.1}",
        label.x,
        value_x
    );
    // The caret is the row's one thin rect.
    let bars: Vec<_> = painted
        .rects
        .iter()
        .filter(|r| {
            r.x >= band.x
                && r.x + r.w <= band.x + band.w + 0.01
                && r.y >= band.y
                && r.y + r.h <= band.y + band.h + 0.01
                && r.w <= 4.0
                && r.h >= 6.0
        })
        .collect();
    assert_eq!(
        bars.len(),
        1,
        "the row draws exactly one caret bar; the thin rects in it are {:?}",
        painted
            .rects
            .iter()
            .filter(|r| r.x >= band.x && r.x + r.w <= band.x + band.w && r.w <= 4.0)
            .map(|r| (r.x, r.y, r.w, r.h))
            .collect::<Vec<_>>()
    );
    let pad = a_config().density.pad_px(a_config().spacing_unit);
    assert!(
        // The bar stands in the pixel column the boundary falls in — never in a
        // column of the glyph.
        bars[0].x >= (label.x + m.width(&label.text)).floor() - 0.01,
        "the bar begins at {:.1} while the drawn text ends at {:.1}: the caret stands on the \
         last glyph it is between",
        bars[0].x,
        label.x + m.width(&label.text)
    );
    // …and it is the text's own end that follows, not a bar stranded at the
    // field's edge: the air between them is the field's pad.
    assert!(
        bars[0].x <= label.x + m.width(&label.text) + pad + 1.0,
        "the bar is at {:.1} and the drawn text ends at {:.1}: the caret is not at the text it \
         belongs to",
        bars[0].x,
        label.x + m.width(&label.text)
    );
}

/// A click in a **scrolled** field lands on the character under the pointer.
///
/// The field shows the value's tail, so the character at a given `x` is no longer
/// the character with that number in the value: the click has to be resolved in the
/// window and shifted by where the window starts. Measured against the whole value
/// from the value's own left edge — which is what the row used to do — the same
/// click lands near the value's **beginning**, and the next character the person
/// types goes into the middle of a path they were not pointing at.
#[test]
fn a_click_in_a_scrolled_modal_field_lands_on_the_character_under_the_pointer() {
    let value = "C:/Users/tester/Documents/git/handover-notes-2026-11-08.txt";
    let mut app = a_field_panel(value);
    let band = modal_row_band(&mut app);
    let m = chrome::modal_measurer(
        &chrome::Measurer::new(face(), a_config().font_px),
        &a_config(),
    );
    let (value_x, window) = app
        .modal_input_window(0)
        .expect("the row is drawn, and it is an input row");
    assert!(window.cut, "the case is a field that had to scroll");
    // The **third** character of what is on the screen.
    let shown: Vec<char> = window.text.chars().collect();
    let before: String = shown[..2].iter().collect();
    let at = shown[2];
    let text_x = window.text_x(value_x, &|text| m.width(text));
    // Three quarters across the glyph: clearly in its right half, so the caret
    // goes after it (the exact half is a float tie).
    let x = text_x + m.width(&before) + m.width(&at.to_string()) * 0.75;
    app.window_click((x, band.y + band.h / 2.0));
    let caret = match app.modal_rows().first() {
        Some(ModalRow::Input { field, .. }) => field.caret(),
        other => panic!("the panel still has its field: {other:?}"),
    };
    assert_eq!(
        caret,
        window.start + 3,
        "the click was on the {at:?} at character {}, and the caret went to {caret}",
        window.start + 2
    );
}

/// A **path with the keyboard** scrolls, and a path without it keeps both ends.
///
/// The two halves are one row's two jobs: read and edit. At rest the folder-key
/// dialog's *Key file* row is a sentence — `/tmp/…/id_ed25519` — and the middle
/// cut is what shows the folder it is in and the file it is called
/// (`modal_content.rs` pins that, and this test does not touch it). The moment the
/// row has the keyboard a person is typing into it, and the characters they are
/// next to have to be on the screen: the row then shows the window around its
/// caret, like every other value.
#[test]
fn a_path_field_with_the_keyboard_scrolls_to_its_caret() {
    let path = format!("/tmp/{}/id_ed25519", "deep-folder/".repeat(12));
    let mut app = a_window();
    app.open_modal(
        Modal::new(
            "Folder key",
            vec![ModalRow::Input {
                key: emuterra_ui::folder_key_dialog::FILE_FIELD.to_string(),
                label: "Key file".into(),
                field: Field::with_text(&path),
            }],
        ),
        emuterra_ui::icons::IconId("host"),
    );
    let band = modal_row_band(&mut app);
    // The click on the label: the row takes the keyboard, and the caret goes to the
    // end of the path — which is where a person who is about to type belongs.
    app.click_at(band.x + 2.0, band.y + band.h / 2.0);
    let painted = app.paint_frame(SIZE);
    let (_value_x, window) = app
        .modal_input_window(0)
        .expect("the row is drawn, and it is an input row");
    assert!(window.cut, "a path this long does not fit: {window:?}");
    assert!(
        painted.labels.iter().any(|l| l.text == window.drawn),
        "the focused path is drawn as the window around its caret, not as a middle cut: {:?}",
        painted
            .labels
            .iter()
            .filter(|l| l.text.contains("ed25519") || l.text.contains("tmp"))
            .map(|l| l.text.clone())
            .collect::<Vec<_>>()
    );
    assert!(
        window.drawn.ends_with("id_ed25519"),
        "and the file it is called is on the screen: {:?}",
        window.drawn
    );
}

/// The window's click rule and the field's click rule are **one** rule.
///
/// `Field::caret_after_click` and `Window::caret_after_click` are two functions
/// because a field and a window are two things, and the window is what a long
/// value needs. The claim here is that they do not disagree: for a value that
/// fits — a window that is not cut and starts at the value's first character —
/// every click answers the same caret in both, and the two surfaces cannot drift
/// into two answers to "where does a click put the caret".
#[test]
fn a_window_that_holds_the_whole_value_answers_exactly_what_the_field_answers() {
    let m = chrome::modal_measurer(
        &chrome::Measurer::new(face(), a_config().font_px),
        &a_config(),
    );
    let field = Field::with_text("test");
    let window = emuterra_ui::path_field::Window::of("test", 4, 1000.0, 1.0, &m);
    assert!(
        !window.cut,
        "a thousand pixels of room holds four characters"
    );
    assert_eq!(
        window.start, 0,
        "the window starts at the value's first character"
    );
    for x in [-5.0, 0.0, 3.0, 7.0, 11.0, 25.0, 100.0, 900.0] {
        assert_eq!(
            window.caret_after_click(x, 0.0, field.value().chars().count(), &|t| m.width(t)),
            field.caret_after_click(x, 0.0, &|t| m.width(t)),
            "the field's rule and the window's rule disagree at x {x}"
        );
    }
}
