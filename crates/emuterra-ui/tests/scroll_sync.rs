//! The broadcast's **synchronised scrolling**.
//!
//! ## What this file is for
//!
//! Two things, and the difference between them is the point:
//!
//! 1. the **rule** — [`emuterra_ui::scroll_sync::ScrollSync`], a pure model with no
//!    window in it: who follows, who left, and how far back the source is;
//! 2. the **window** — the wiring in `app.rs`: the source's scroll reaches the
//!    panes that follow, a pane the person scrolls by hand leaves the
//!    synchronisation, and the status strip says so.
//!
//! A model that is right and a window that never asks it is a feature that does
//! not exist, and a window that asks it and gets the wrong answer is a pane that
//! silently did not move — which looks exactly like a pane with nothing to show.
//! So the file has both.
//!
//! ## The panes are fake
//!
//! Every session here is a **fake transport** that says nothing: no host, no
//! process, no network. The panes' history is written straight into the terminal,
//! which is the same door a program's output comes through, so the scrollback the
//! test scrolls is the scrollback the window keeps.

use emuterra_ui::app::TerminalApp;
use emuterra_ui::scroll_sync::{Follower, ScrollSync};
use emuterra_ui::session::Session;
use emuterra_ui::transport::{Transport, TransportExit};

/// How many rows a test's terminal has.
const ROWS: u16 = 24;

/// A transport that says nothing at all.
struct SilentTransport;

impl Transport for SilentTransport {
    fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
        // `WouldBlock` and **not** `Ok(0)`: `Ok(0)` is the end of the program, and
        // a session that has ended is not what a test about scrolling wants.
        Err(std::io::Error::from(std::io::ErrorKind::WouldBlock))
    }

    fn write(&mut self, _bytes: &[u8]) -> std::io::Result<usize> {
        Ok(0)
    }

    fn resize(&mut self, _cols: u16, _rows: u16) -> std::io::Result<()> {
        Ok(())
    }

    fn child_status(&mut self) -> std::io::Result<Option<TransportExit>> {
        Ok(None)
    }

    fn fault(&mut self) -> Option<String> {
        None
    }

    fn is_remote(&self) -> bool {
        false
    }
}

/// A session with `history` lines of **scrollback** behind its screen.
///
/// The history is written through the terminal, so it is the scrollback the grid
/// keeps — the same one a program's output would fill. A screen that is `ROWS`
/// rows high holds `ROWS` lines before anything scrolls off, so the corpus is
/// `ROWS + history` lines long.
fn a_session_with_history(history: usize) -> Session {
    let mut session = Session::from_transport(Box::new(SilentTransport), 80, ROWS);
    let mut text = String::new();
    for line in 0..(ROWS as usize + history) {
        if line > 0 {
            text.push_str("\r\n");
        }
        text.push_str(&format!("line {line}"));
    }
    session.terminal_mut().advance(text.as_bytes());
    session
}

/// The window's bindings, read the way the front-ends read them.
fn bindings(settings: &emuterra_session::Settings) -> emuterra_ui::app::Bindings {
    emuterra_ui::app::Bindings::from_settings(settings).expect("the default bindings parse")
}

/// A window with the given panes, each with its own history.
///
/// The **last** pane is the active one — `add_pane` makes the pane it adds the
/// active one, and the active pane is where the keyboard goes.
fn an_app_with_panes(panes: &[(&str, usize)]) -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    let metrics = emuterra_termgpu::RenderMetrics::from_settings(&settings);
    let chrome = emuterra_ui::chrome::ChromeConfig::from_settings(&settings);
    let mut app = TerminalApp::new(
        "emuterra",
        std::ffi::OsString::from("/bin/sh"),
        metrics,
        emuterra_termgpu::Faces::single(a_font()),
        bindings(&settings),
        60,
        chrome,
    );
    for (title, history) in panes {
        app.add_pane(a_session_with_history(*history), (*title).to_string());
    }
    app
}

/// A window with **two** panes, `web-1` and `db-1`, each with sixteen lines of
/// history. The **second** pane is the active one.
fn an_app_with_two_panes() -> TerminalApp {
    an_app_with_panes(&[("web-1", 16), ("db-1", 16)])
}

/// The test's font.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

// -- the rule -----------------------------------------------------------------

#[test]
fn a_scrolled_source_scrolls_its_followers() {
    let mut sync = ScrollSync::new();
    sync.set_followers(vec![Follower::new(1, 100), Follower::new(2, 100)]);
    assert_eq!(
        sync.on_source_scroll(5),
        vec![(1, 5), (2, 5)],
        "the followers go as far back as the source"
    );
}

#[test]
fn a_follower_with_less_history_is_clamped() {
    let mut sync = ScrollSync::new();
    // The source has a hundred lines of history and is ten lines back from the
    // bottom — so its **top** is the ninetieth line, and the distance from the
    // bottom is ten. The first follower has fifty lines of history: it can show
    // either, and the two are not the same place. The second has three lines and
    // cannot show either: it goes as far back as it has.
    sync.set_followers(vec![Follower::new(1, 50), Follower::new(2, 3)]);
    assert_eq!(
        sync.on_source_scroll(10),
        vec![(1, 10), (2, 3)],
        "the followers go as far back as the source — the distance from the \
         bottom, not the row at the top of its view — and the one with less \
         history is clamped to what it has"
    );
}

#[test]
fn a_pane_scrolled_by_hand_detaches() {
    let mut sync = ScrollSync::new();
    sync.set_followers(vec![Follower::new(1, 100), Follower::new(2, 100)]);
    assert!(
        sync.on_manual_scroll(1),
        "the pane that was scrolled by hand detaches"
    );
    assert!(sync.is_detached(1), "and it stays detached");
    assert_eq!(
        sync.on_source_scroll(5),
        vec![(2, 5)],
        "a detached pane does not follow the source any more"
    );
    assert!(
        !sync.on_manual_scroll(1),
        "a pane that is already detached does not detach twice"
    );
}

#[test]
fn toggling_broadcast_rejoins_every_pane() {
    let mut sync = ScrollSync::new();
    sync.set_followers(vec![Follower::new(1, 100), Follower::new(2, 100)]);
    sync.on_manual_scroll(1);
    assert_eq!(sync.on_source_scroll(5), vec![(2, 5)]);
    sync.rejoin_all();
    assert_eq!(
        sync.on_source_scroll(5),
        vec![(1, 5), (2, 5)],
        "the broadcast toggle puts every pane back in step"
    );
}

#[test]
fn a_closed_pane_takes_its_place_with_it() {
    let mut sync = ScrollSync::new();
    sync.set_followers(vec![Follower::new(1, 100), Follower::new(2, 100)]);
    sync.on_manual_scroll(2);
    sync.remove_pane(1);
    // Pane 2 is now pane 1, and it is **still** the detached one: a detached
    // pane that was not shifted would detach somebody else's pane.
    assert!(
        sync.is_detached(1),
        "the detached pane moved down with the panes"
    );
    assert_eq!(sync.followers(), &[Follower::new(1, 100)]);
}

// -- the window ---------------------------------------------------------------

#[test]
fn the_panes_hold_the_history_the_test_asked_for() {
    let app = an_app_with_two_panes();
    assert_eq!(
        app.active_scrollback_len(),
        16,
        "the pane's scrollback is the sixteen lines the test wrote"
    );
}

#[test]
fn broadcast_off_scrolls_nothing_else() {
    let mut app = an_app_with_two_panes();
    // The broadcast is **off**, and the pane that has the keyboard scrolls.
    app.on_wheel(1.0);
    assert_eq!(
        app.pane_viewport_top(1),
        3,
        "the pane that has the keyboard moved"
    );
    assert_eq!(
        app.pane_viewport_top(0),
        0,
        "the other pane did not move: the broadcast is off"
    );
}

#[test]
fn the_source_scrolls_the_followers_in_the_window() {
    let mut app = an_app_with_two_panes();
    assert!(app.toggle_broadcast(), "the broadcast is on");
    app.on_wheel(1.0);
    assert_eq!(
        app.pane_viewport_top(1),
        3,
        "the source moved three lines back"
    );
    assert_eq!(
        app.pane_viewport_top(0),
        3,
        "the pane that follows went as far back as the source"
    );
}

#[test]
fn a_follower_with_less_history_is_clamped_in_the_window() {
    // Three panes follow the source. The first has sixteen lines of history, the
    // second **eight** — enough for the distance from the bottom (three lines) and
    // not enough for the row at the top of the source's view (the thirteenth) — and
    // the third has two lines and cannot show either.
    let mut app = an_app_with_panes(&[("web-1", 16), ("cache-1", 8), ("short-1", 2), ("db-1", 16)]);
    assert!(app.toggle_broadcast(), "the broadcast is on");
    app.on_wheel(1.0);
    assert_eq!(
        app.pane_viewport_top(3),
        3,
        "the source moved three lines back"
    );
    assert_eq!(
        app.pane_viewport_top(0),
        3,
        "the pane with sixteen lines of history followed"
    );
    assert_eq!(
        app.pane_viewport_top(1),
        3,
        "the pane with eight lines of history followed: three lines back is not \
         the same place as the thirteenth line"
    );
    assert_eq!(
        app.pane_viewport_top(2),
        2,
        "the pane with two lines of history went as far back as it had"
    );
}

#[test]
fn a_pane_scrolled_by_hand_leaves_the_synchronisation() {
    let mut app = an_app_with_two_panes();
    assert!(app.toggle_broadcast(), "the broadcast is on");
    // The other pane gets the keyboard, and the person scrolls it by hand: it is
    // **not** the source, so it leaves the synchronisation.
    assert!(app.focus_pane(0), "the other pane has the keyboard now");
    app.on_wheel(1.0);
    assert_eq!(
        app.pane_viewport_top(0),
        3,
        "the pane the person scrolled moved"
    );
    // The source moves: the pane that left does not follow.
    app.focus_pane(1);
    app.on_wheel(1.0);
    app.on_wheel(1.0);
    assert_eq!(app.pane_viewport_top(1), 6, "the source moved on");
    assert_eq!(
        app.pane_viewport_top(0),
        3,
        "the pane that was scrolled by hand did not follow"
    );
}

#[test]
fn the_strip_says_which_pane_left() {
    let mut app = an_app_with_two_panes();
    assert!(app.toggle_broadcast(), "the broadcast is on");
    app.focus_pane(0);
    app.on_wheel(1.0);
    let note = app.note().to_string();
    assert!(
        note.contains("web-1"),
        "the strip names the pane that left: {note:?}"
    );
    assert!(note.contains("scrolled by hand"), "and says why: {note:?}");
}

#[test]
fn toggling_broadcast_rejoins_every_pane_in_the_window() {
    let mut app = an_app_with_two_panes();
    assert!(app.toggle_broadcast(), "the broadcast is on");
    app.focus_pane(0);
    app.on_wheel(1.0);
    assert_eq!(
        app.pane_viewport_top(0),
        3,
        "the pane left the synchronisation"
    );
    app.focus_pane(1);
    app.on_wheel(1.0);
    app.on_wheel(1.0);
    assert_eq!(app.pane_viewport_top(1), 6, "the source moved on");
    assert_eq!(
        app.pane_viewport_top(0),
        3,
        "the pane that had left did not follow"
    );
    // The broadcast is turned off and on again: every pane is back in step, and
    // it joins **where the source stands**.
    assert!(!app.toggle_broadcast(), "the broadcast is off");
    assert!(app.toggle_broadcast(), "and on again");
    assert_eq!(
        app.pane_viewport_top(0),
        6,
        "the pane that had left joined where the source stands"
    );
    app.on_wheel(1.0);
    assert_eq!(app.pane_viewport_top(1), 9, "the source moved on again");
    assert_eq!(
        app.pane_viewport_top(0),
        9,
        "and the pane that had left follows it again"
    );
}
