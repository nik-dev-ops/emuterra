//! A **tab is a tree**.
//!
//! ## What changed, and what these tests hold down
//!
//! These are the window's own tests of that:
//!
//! * `a_split_is_one_tab_entry` — the strip does not grow when a pane is cut.
//! * `the_tab_title_is_the_focused_pane_with_a_count` — the entry names the pane
//!   that has the focus and counts the ones behind it.
//! * `the_first_half_of_a_cut_can_be_cut` — the chain's limit is gone: **either**
//!   half of a cut may be cut again.
//! * `closing_the_last_pane_of_a_tab_closes_the_tab` — a tab never shows an empty
//!   pane, so the tab goes with its last pane.
//! * `broadcast_reaches_the_panes_of_the_active_tab`.
//!
//! `three_splits_tile_without_overlapping`,
//! `a_split_too_narrow_to_use_says_so_and_changes_nothing` and
//! `dragging_the_divider_never_makes_a_pane_smaller_than_the_minimum` are in
//! [`window_features`](window_features.rs).

use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::split::SplitAxis;
use std::sync::{Arc, Mutex};

/// The window the geometry is measured in: 816×639 is the screenshot size,
/// so the numbers are about a window somebody has looked at.
const WINDOW: (u32, u32) = (816, 639);

fn settings() -> emuterra_session::Settings {
    emuterra_session::Settings::default()
}

/// The settings of a window whose **minimum pane** is four columns.
///
/// The schema's own default is twenty, and twenty columns of a pane that is
/// already a quarter of the window is more than the window has: a cut inside
/// such a half could not be **dragged** at all, because neither half of it could
/// ever be twenty columns wide.
fn settings_with_small_minimums() -> emuterra_session::Settings {
    let mut s = settings();
    s.set("ui.split_min_cols", "4")
        .expect("ui.split_min_cols is a number");
    s
}

/// An application with **one** session in **one** tab.
///
/// The session is a local shell of the test's own: no host is touched, and the
/// grid is the one a local shell is born with.
fn an_app() -> TerminalApp {
    an_app_over(settings())
}

/// The same, over settings that are handed over.
fn an_app_over(s: emuterra_session::Settings) -> TerminalApp {
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    TerminalApp::with_session(
        "hosts",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&s),
    )
}

/// The terminal band the panes are drawn in.
fn terminal_band(app: &TerminalApp) -> emuterra_ui::chrome::Band {
    app.layout_for(WINDOW).terminal
}

/// A transport that **counts** the resizes it is given.
///
/// The window's own answer to "was the program resized?" is the transport's:
/// the pane's program is a child of a pty, and the pty is told a new size
/// through [`emuterra_ui::transport::Transport::resize`].
struct CountingTransport {
    resizes: Arc<Mutex<Vec<(u16, u16)>>>,
}

impl emuterra_ui::transport::Transport for CountingTransport {
    fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
        Err(std::io::Error::from(std::io::ErrorKind::WouldBlock))
    }

    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        Ok(bytes.len())
    }

    fn resize(&mut self, cols: u16, rows: u16) -> std::io::Result<()> {
        self.resizes
            .lock()
            .expect("the counter's lock")
            .push((cols, rows));
        Ok(())
    }

    fn child_status(&mut self) -> std::io::Result<Option<emuterra_ui::transport::TransportExit>> {
        Ok(None)
    }

    fn fault(&mut self) -> Option<String> {
        None
    }

    fn is_remote(&self) -> bool {
        false
    }
}

/// The sizes the recording transport was given, in the order it was given them.
type Resizes = Arc<Mutex<Vec<(u16, u16)>>>;

/// The application, over a **recording** transport, and the counter.
///
/// The **first** pane is the recording one, so the count is the number of
/// times the pane on the **left** of a cut was told a new size.
fn an_app_over_a_recording_transport() -> (TerminalApp, Resizes) {
    let resizes = Arc::new(Mutex::new(Vec::new()));
    let session = emuterra_ui::session::Session::from_transport(
        Box::new(CountingTransport {
            resizes: resizes.clone(),
        }),
        80,
        24,
    );
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let s = settings();
    let app = TerminalApp::with_session(
        "hosts",
        session,
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&s),
    );
    (app, resizes)
}

/// A split is **one** tab entry, not two.
#[test]
fn a_split_is_one_tab_entry() {
    let mut app = an_app();
    let tabs_before = app.tab_titles().len();
    let panes_before = app.pane_count();

    assert!(app.split_pane(SplitAxis::Vertical), "the cut was made");

    assert_eq!(app.pane_count(), panes_before + 1, "the cut made a pane");
    assert_eq!(
        app.tab_titles().len(),
        tabs_before,
        "and the tab strip did not grow: the halves of a cut share one entry"
    );
    assert_eq!(
        app.tab_count(),
        tabs_before,
        "the window's own count of tabs agrees with the strip"
    );
}

/// The entry names the **focused** pane, and counts the ones behind it.
#[test]
fn the_tab_title_is_the_focused_pane_with_a_count() {
    let mut app = an_app();
    let before = app.tab_titles();
    let title_before = before
        .last()
        .map(|t| t.title.clone())
        .expect("the session's own tab");

    assert!(app.split_pane(SplitAxis::Vertical), "the cut was made");

    let after = app.tab_titles();
    let title_after = after
        .last()
        .map(|t| t.title.clone())
        .expect("the session's own tab");
    assert_ne!(
        title_before, title_after,
        "the entry names the pane that has the focus now"
    );
    assert!(
        title_after.ends_with(" +1"),
        "and counts the pane behind it: {title_after:?}"
    );
    assert_eq!(after.len(), before.len(), "and it is still one entry");
}

/// **Either** half of a cut may be cut again.
///
/// The chain's limit was that only the **second** half could be cut, because a pane
/// was "the second half of every cut above it". The tree has no such rule: the left
/// half of a cut can be cut in two, and the pane that was beside it stays where it
/// is.
#[test]
fn the_first_half_of_a_cut_can_be_cut() {
    let mut app = an_app();
    let band = terminal_band(&app);

    assert!(app.split_pane(SplitAxis::Vertical), "the first cut");
    let right = app.pane_bands(WINDOW)[1].1;

    // The **first** half — the pane the cut was made on — is the one that is cut
    // again. Under the chain this was impossible.
    assert!(app.focus_pane(0), "the first half has the focus now");
    assert!(
        app.split_pane(SplitAxis::Vertical),
        "the first half was cut"
    );

    let bands = app.pane_bands(WINDOW);
    assert_eq!(bands.len(), 3, "three panes");
    let (first, second, third) = (bands[0].1, bands[1].1, bands[2].1);
    // The two new halves share the **left** half of the window…
    assert_eq!(first.x, band.x, "the first half did not move");
    assert!((second.x + second.w - (band.x + band.w * 0.5)).abs() < 0.001);
    // …and the pane that was beside them is **still** in the right half, where it
    // was: the chain used to push it down the chain instead.
    assert!(
        (third.x - (band.x + band.w * 0.5)).abs() < 0.001,
        "the pane beside the cut stayed in the right half: {third:?}"
    );
    assert!(
        (third.w - right.w).abs() < 0.001,
        "and kept its width: {third:?}"
    );
    assert!(
        (first.w + second.w + third.w - band.w).abs() < 0.001,
        "and the three tile the band: {first:?} {second:?} {third:?}"
    );
}

/// A tab goes with its **last** pane.
///
/// A tab never shows an empty pane, so closing the last pane of a tab closes the
/// tab — and the tab that took its place is what is showing.
#[test]
fn closing_the_last_pane_of_a_tab_closes_the_tab() {
    let mut app = an_app();
    assert!(app.split_pane(SplitAxis::Vertical), "the cut was made");
    assert_eq!(app.pane_count(), 2, "two panes in one tab");
    let tabs_before = app.tab_titles().len();

    // Closing **one** of the two leaves the tab with the other.
    assert!(app.close_pane(0), "the window is still there");
    assert_eq!(app.pane_count(), 1, "one pane is left");
    assert_eq!(
        app.tab_titles().len(),
        tabs_before,
        "and the tab is still there: it holds a pane"
    );

    // Closing the **last** one closes the tab with it.
    assert!(app.close_pane(0), "the window is still there");
    assert_eq!(app.pane_count(), 0, "no panes are left");
    assert_eq!(
        app.tab_titles().len(),
        tabs_before - 1,
        "and the tab went with its last pane"
    );
}

/// Two cuts may **share** an owner, and the divider that is dragged is the one
/// that was asked for.
///
/// The **left spine** of `Split(Split(a, b), c)` has two cuts whose **first
/// halves** are the same pane — so naming a divider by the pane that owns it
/// would make the two cuts one target, and a drag would move the wrong one.
/// The divider is named by its **index** in the window's list, and this is what
/// holds that.
#[test]
fn two_cuts_that_share_an_owner_are_two_draggable_dividers() {
    let mut app = an_app_over(settings_with_small_minimums());
    // A cut, and then a cut of the **first** half — the tree's left spine.
    assert!(app.split_pane(SplitAxis::Vertical), "the first cut");
    assert!(app.focus_pane(0), "the first half has the focus now");
    assert!(
        app.split_pane(SplitAxis::Vertical),
        "the first half was cut"
    );

    let dividers = app.split_dividers(WINDOW);
    assert_eq!(dividers.len(), 2, "two cuts, two dividers");
    assert_eq!(
        dividers[0].pane, dividers[1].pane,
        "and the two cuts share the pane that owns them: {dividers:?}"
    );

    // The size the window is measured in, so the drag has a band to work on.
    app.refresh_hits(WINDOW);
    let before = app.pane_bands(WINDOW);
    let inner = app.split_dividers(WINDOW)[1].at;
    app.drag_divider_to(1, inner, inner + 20.0);
    let after = app.pane_bands(WINDOW);
    assert!(
        (after[0].1.w - before[0].1.w).abs() > 1.0,
        "the **inner** cut moved: {} and {}",
        before[0].1.w,
        after[0].1.w
    );
    assert!(
        (after[2].1.w - before[2].1.w).abs() < 0.001,
        "and the outer one did not: {} and {}",
        before[2].1.w,
        after[2].1.w
    );
}

/// Closing one pane of a tab that holds others closes **no** tab, and the tab
/// that is showing does not move.
///
/// The rule "the tab that took the closed tab's place" is about a **tab** that
/// closed. A pane that closed inside a tab that still holds panes closed no
/// tab, and the strip's selection stays where it was.
#[test]
fn closing_a_pane_of_a_tab_that_stays_leaves_the_active_tab_alone() {
    let mut app = an_app();
    // A second tab, and then a cut in the **first** one: the first tab now holds
    // two panes, so closing one of them does not close the tab.
    assert!(app.open_local_tab(), "a second tab opened");
    app.select_tab(1);
    assert!(
        app.split_pane(SplitAxis::Vertical),
        "a cut in the first tab"
    );
    app.select_tab(2);
    let active = app.active_tab();
    assert_eq!(app.pane_count(), 3, "three panes in two tabs");

    assert!(app.close_pane(0), "one pane of the first tab is closed");
    assert_eq!(app.pane_count(), 2, "and the first tab still holds a pane");
    assert_eq!(
        app.active_tab(),
        active,
        "the tab that is showing did not move"
    );
}

/// A broadcast reaches the panes of **every selected tab**.
///
/// This used to be "the panes of the **active tab**".
#[test]
fn broadcast_reaches_the_panes_of_every_selected_tab() {
    let mut app = an_app();
    // A second **tab**: a local shell of its own, in a tab of its own.
    assert!(app.open_local_tab(), "a second tab opened");
    assert_eq!(app.pane_count(), 2, "two panes, in two tabs");

    // Two panes in the **first session** tab, by a cut: the second tab is the active
    // one after it opens, so go back to the first (strip index 1 — Home is 0) and
    // cut there.
    assert!(app.select_tab(1), "the first session tab is showing");
    assert!(
        app.split_pane(SplitAxis::Horizontal),
        "the cut was made: {}",
        app.note()
    );
    assert_eq!(app.pane_count(), 3, "three panes, in two tabs");
    assert_eq!(app.broadcast_tabs(), vec![0, 1], "both tabs are selected");

    app.toggle_broadcast();
    assert!(app.broadcast_is_on(), "the broadcast is on");

    // Every pane of both tabs, in tree order.
    let targets = app.write_targets_for(b"echo BROADCAST\r");
    assert_eq!(
        targets.len(),
        3,
        "the broadcast reaches both tabs, and the split tab's sibling: {targets:?}"
    );

    // Deselect the first tab: the **other** tab's pane receives, and so does the
    // pane the keyboard is in — the focused pane is the source of the keystroke and
    // always receives. The split's **sibling** (pane 0) belongs to the deselected
    // tab and is silent.
    assert_eq!(
        app.toggle_broadcast_tab(0),
        Some(false),
        "the first tab was deselected"
    );
    let mut targets = app.write_targets_for(b"echo ONLY-THE-OTHER\r");
    targets.sort_unstable();
    assert_eq!(
        targets,
        vec![1, 2],
        "the selected tab and the focused source, and not the split's sibling:          {targets:?}"
    );
    assert!(
        !targets.contains(&0),
        "a pane of the deselected tab that is not the source receives nothing"
    );
    assert_eq!(
        app.status_strip("12:00").broadcast,
        Some(2),
        "the bar counts the sessions a keystroke reaches"
    );

    // Select it again: the split's sibling comes back with it.
    assert_eq!(app.toggle_broadcast_tab(0), Some(true));
    assert_eq!(
        app.write_targets_for(b"x").len(),
        3,
        "the split tab contributes every one of its panes"
    );
}

// * `next_pane_follows_the_reading_order_and_wraps` — the cycle follows the
//   **screen's** order and not the tree's.
// * `swap_moves_the_session_not_the_rectangle` — the panes trade places and
//   the cut does not move.
// * `split_here_cuts_the_pane_under_the_pointer` — the menu's row cuts the
//   pane the pointer was on.
// * `quad_from_the_menu_makes_four_panes` — the *View* row makes the 2×2 grid.
// * `a_divider_drag_resizes_the_programs_once_on_release` — the divider moves
//   under the pointer and the programs are resized **once**, on the release.
// * `ctrl_tab_still_cycles_tabs` — the pane cycle did not take `Ctrl+Tab`.

/// `Ctrl+Alt+Right` — the **next pane** chord.
fn ctrl_alt_right() -> Key {
    Key {
        code: KeyCode::Right,
        ctrl: true,
        shift: false,
        alt: true,
    }
}

/// `Ctrl+Tab` — the **next tab** chord, which the pane cycle did not take.
fn ctrl_tab() -> Key {
    Key {
        code: KeyCode::Tab,
        ctrl: true,
        shift: false,
        alt: false,
    }
}

/// The cycle follows the **reading order** and wraps round.
///
/// ## Why the tree's order is not the answer
///
/// The tree's own order for this shape is `A, C, B` — the tree is
/// `Split(Split(A, C), B)` — and the **screen's** order is `A, B, C`: `A` is
/// the top-left pane, `B` the right-hand one and `C` the bottom-left one. A
/// person reads the screen, so the cycle follows the screen.
///
/// The test is sharp because the two orders differ: a cycle that followed the
/// tree would go from `A` to `C`, and this asserts that it goes to `B`.
#[test]
fn next_pane_follows_the_reading_order_and_wraps() {
    let mut app = an_app();
    app.refresh_hits(WINDOW);
    // A cut, and then a cut of the **first** half: the tree's left spine.
    assert!(app.split_pane(SplitAxis::Vertical), "the first cut");
    assert!(app.focus_pane(0), "the first half has the focus now");
    assert!(
        app.split_pane(SplitAxis::Horizontal),
        "the first half was cut"
    );
    assert_eq!(app.pane_count(), 3, "three panes");
    // The pane that was cut has the focus now.
    assert_eq!(
        app.active_pane_index(),
        Some(2),
        "the new pane has the focus"
    );

    // From the bottom-left pane the cycle wraps round to the top-left one.
    assert!(app.next_pane(), "the cycle moved");
    assert_eq!(
        app.active_pane_index(),
        Some(0),
        "the cycle wraps round to the first pane in reading order"
    );
    // And from there the next pane in **reading** order is the right-hand one
    // — and not the bottom-left one, which is the tree's order.
    assert!(app.next_pane(), "the cycle moved");
    assert_eq!(
        app.active_pane_index(),
        Some(1),
        "the next pane in reading order is the right-hand one"
    );
    assert!(app.next_pane(), "the cycle moved");
    assert_eq!(app.active_pane_index(), Some(2), "and round again");
    // And backwards.
    assert!(app.prev_pane(), "the cycle moved back");
    assert_eq!(app.active_pane_index(), Some(1), "the previous pane");

    // The chord is the window's own, and it is **not** `Ctrl+Tab`.
    let bindings =
        emuterra_ui::app::Bindings::from_settings(&settings()).expect("the bindings parse");
    assert_eq!(
        emuterra_ui::app::action_for(ctrl_alt_right(), &bindings),
        emuterra_ui::app::Action::NextPane,
        "`Ctrl+Alt+Right` is the next pane"
    );
}

/// The swap moves the **session** and not the rectangle.
///
/// The panes trade places on the screen, and the cut — the divider and its
/// ratio — stays exactly where it was.
#[test]
fn swap_moves_the_session_not_the_rectangle() {
    let mut app = an_app();
    app.refresh_hits(WINDOW);
    assert!(app.split_pane(SplitAxis::Vertical), "the cut was made");
    app.refresh_hits(WINDOW);
    assert!(app.focus_pane(0), "the left pane has the focus");
    let before = app.pane_bands(WINDOW);
    let divider_before = app.split_dividers(WINDOW)[0].at;

    assert!(app.swap_pane(true), "the panes traded places");

    let after = app.pane_bands(WINDOW);
    assert_eq!(
        after[0].0, before[1].0,
        "the pane that was on the right is on the left now"
    );
    assert_eq!(
        after[1].0, before[0].0,
        "and the other way round: the session moved, the rectangle did not"
    );
    assert!(
        (app.split_dividers(WINDOW)[0].at - divider_before).abs() < 0.001,
        "the cut did not move: {} and {}",
        divider_before,
        app.split_dividers(WINDOW)[0].at
    );
    // The focus followed the **pane**, and not the rectangle.
    assert_eq!(
        app.active_pane_index(),
        Some(0),
        "the focused pane is the same pane, wherever it is drawn"
    );
}

/// *Split Here* cuts the **pane under the pointer**.
#[test]
fn split_here_cuts_the_pane_under_the_pointer() {
    let mut app = an_app();
    app.refresh_hits(WINDOW);
    assert!(app.split_pane(SplitAxis::Vertical), "the first cut");
    app.refresh_hits(WINDOW);
    let before = app.pane_bands(WINDOW);
    let right = before[1].1;
    // The pointer is over the **right** pane.
    let at = (right.x + right.w / 2.0, right.y + right.h / 2.0);

    app.open_context_menu(at);
    app.run_context_action(emuterra_ui::context_menu::ContextAction::SplitHere);

    assert_eq!(app.pane_count(), 3, "the pane under the pointer was cut");
    let after = app.pane_bands(WINDOW);
    assert!(
        (after[0].1.w - before[0].1.w).abs() < 0.001
            && (after[0].1.h - before[0].1.h).abs() < 0.001,
        "the left pane did not move: {:?} and {:?}",
        before[0].1,
        after[0].1
    );
    // The right pane was cut **across its longer dimension**: it is taller
    // than it is wide, so it was cut one above the other.
    let (top, bottom) = (after[1].1, after[2].1);
    assert!(
        (top.x - right.x).abs() < 0.001 && (bottom.x - right.x).abs() < 0.001,
        "the two halves are where the right pane was: {top:?} and {bottom:?}"
    );
    assert!(
        (top.h + bottom.h - right.h).abs() < 0.001,
        "and they tile it: {top:?} and {bottom:?} against {right:?}"
    );
}

/// The *View* row makes the **2×2 grid** of the design.
///
/// Four panes, and they tile the band: no overlap, and no pixel left over.
#[test]
fn quad_from_the_menu_makes_four_panes() {
    let mut app = an_app_over(settings_with_small_minimums());
    app.refresh_hits(WINDOW);
    let band = terminal_band(&app);

    assert!(
        app.run_chrome_action_value("View", emuterra_ui::chrome::ChromeAction::SplitIntoFour),
        "the row made the quad"
    );

    assert_eq!(app.pane_count(), 4, "four panes");
    let panes = app.pane_bands(WINDOW);
    assert_eq!(panes.len(), 4, "and four rectangles");
    // Two by two: every pane is in the left or the right half, and in the top
    // or the bottom half, and no two of them overlap.
    let area: f32 = panes.iter().map(|(_, r)| r.w * r.h).sum();
    assert!(
        (area - band.w * band.h).abs() < 1.0,
        "the four panes do not tile the band: {area} against {}",
        band.w * band.h
    );
    for (i, (_, a)) in panes.iter().enumerate() {
        for (_, b) in panes.iter().skip(i + 1) {
            let overlap_x = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
            let overlap_y = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
            assert!(
                overlap_x <= 0.001 || overlap_y <= 0.001,
                "two of the four panes overlap: {a:?} and {b:?}"
            );
        }
    }
    // The focus is still on the pane that was cut: the quad is a change of
    // the shape, not of the focus.
    assert_eq!(app.active_pane_index(), Some(0), "the focus did not move");
}

/// The divider's drag resizes the programs **once**, on the release.
///
/// "The programs are resized once, when the button is released". The
/// **transport** is the recording one, so the count is the number of `resize`
/// calls the pane's program was given.
#[test]
fn a_divider_drag_resizes_the_programs_once_on_release() {
    let (mut app, resizes) = an_app_over_a_recording_transport();
    app.refresh_hits(WINDOW);
    assert!(app.split_pane(SplitAxis::Vertical), "the cut was made");
    app.refresh_hits(WINDOW);
    let band = terminal_band(&app);
    let divider = app.split_dividers(WINDOW)[0].at;
    let y = band.y + band.h / 2.0;
    let before = resizes.lock().expect("the counter's lock").len();

    // The press is **on** the divider, and the drag pulls it to the right.
    app.on_button_pressed((divider, y));
    for step in [12.0, 24.0, 36.0] {
        app.on_pointer_moved(divider + step, y);
        assert_eq!(
            resizes.lock().expect("the counter's lock").len(),
            before,
            "the drag resized the program: the divider moves under the pointer and the \
             programs are resized when the button is released"
        );
    }

    app.on_button_released();

    assert_eq!(
        resizes.lock().expect("the counter's lock").len(),
        before + 1,
        "the release resized the program exactly once"
    );
}

/// **A multi-step drag follows the pointer, not its own trail**.
///
/// The old arithmetic rebuilt the splitter from the **current** ratio and then
/// added the pointer's **whole** travel since the press, so each motion
/// re-applied every earlier step: a second move to +20 from the press landed at
/// `start + 10 + 20`, and the divider ran away. The drag now measures from the
/// ratio recorded at the press, so +10 then +20 is `start + 20`, and moving back
/// to the press's own column restores the ratio exactly.
#[test]
fn a_multi_step_divider_drag_measures_every_step_from_the_press() {
    let mut app = an_app_over(settings_with_small_minimums());
    app.refresh_hits(WINDOW);
    assert!(app.split_pane(SplitAxis::Vertical), "the cut was made");
    app.refresh_hits(WINDOW);

    let band = terminal_band(&app);
    let len = band.w;
    let divider = app.split_dividers(WINDOW)[0].at;
    let start = (divider - band.x) / len;
    let y = band.y + band.h / 2.0;

    app.on_button_pressed((divider, y));
    assert!(app.on_pointer_moved(divider + 10.0, y));
    assert!(app.on_pointer_moved(divider + 20.0, y));

    let at = app.split_dividers(WINDOW)[0].at;
    let wanted = band.x + len * (start + 20.0 / len);
    let ran_away = band.x + len * (start + 30.0 / len);
    assert!(
        (at - wanted).abs() <= 1.0,
        "the divider is at {at}, and the pointer's +20 from the press is {wanted}: \
         it re-applied an earlier step ({ran_away} would be the run-away position)"
    );
    assert!(
        (at - ran_away).abs() > 5.0,
        "the divider landed at the run-away position {ran_away}: each motion \
         re-applied the travel from the start"
    );

    // The reverse move measures from the same press, so it returns exactly.
    app.on_pointer_moved(divider - 20.0, y);
    let back = app.split_dividers(WINDOW)[0].at;
    let wanted = band.x + len * (start - 20.0 / len);
    assert!(
        (back - wanted).abs() <= 1.0,
        "the reverse move put the divider at {back} rather than {wanted}: the \
         gesture must not accumulate an offset"
    );

    // Back on the press's own column: the ratio is the one the press found.
    app.on_pointer_moved(divider, y);
    let home = app.split_dividers(WINDOW)[0].at;
    assert!(
        (home - divider).abs() <= 1.0,
        "the pointer returned to the press's column and the divider is at {home} \
         rather than {divider}"
    );
    app.on_button_released();
}

/// A drag that crosses the minimum clamps there, and a reverse move comes back.
///
/// The clamp is in `splitter_drag` and stays; what this test holds is that
/// clamping does **not** eat the gesture's origin: after a move far past the
/// left minimum, moving the pointer back to where it went down restores the
/// ratio it started at. The old current-ratio arithmetic accumulated the clamp
/// and could not come back.
#[test]
fn a_clamped_divider_drag_comes_back_when_the_pointer_does() {
    let mut app = an_app_over(settings_with_small_minimums());
    app.refresh_hits(WINDOW);
    assert!(app.split_pane(SplitAxis::Vertical), "the cut was made");
    app.refresh_hits(WINDOW);

    let band = terminal_band(&app);
    let divider = app.split_dividers(WINDOW)[0].at;
    let y = band.y + band.h / 2.0;
    let cell = app.cell_size();
    let (min_cols, _min_rows) = app.split_minimums();

    app.on_button_pressed((divider, y));
    app.on_pointer_moved(band.x - 10_000.0, y);
    let clamped = app.pane_bands(WINDOW)[0].1.w;
    assert!(
        clamped >= f32::from(min_cols) * cell.0 - 0.001,
        "the left half is {clamped} px, fewer than {min_cols} columns"
    );

    // The pointer is back where the button went down: the ratio is the press's.
    app.on_pointer_moved(divider, y);
    let home = app.split_dividers(WINDOW)[0].at;
    assert!(
        (home - divider).abs() <= 1.0,
        "the clamped drag carried an offset: the divider is at {home} rather \
         than the press's {divider}"
    );
    app.on_button_released();
}

/// `Ctrl+Tab` still cycles the **tabs**.
#[test]
fn ctrl_tab_still_cycles_tabs() {
    let mut app = an_app();
    assert!(app.open_local_tab(), "a second tab opened");
    let before = app.active_tab();

    let action = app.press(ctrl_tab()).expect("the key means something");
    assert_eq!(
        action,
        emuterra_ui::app::Action::NextTab,
        "`Ctrl+Tab` is the tab cycle"
    );
    app.apply(action);

    assert_ne!(
        app.active_tab(),
        before,
        "the tab that is showing did not move: the pane cycle took the chord"
    );
}

/// **A click in a pane that reports the mouse still gives it the keyboard.**
///
/// `htop` turns mouse reporting on. The press must reach the program **and** the
/// window must focus that pane, or the sibling keeps the keyboard and `q` closes
/// nothing.
#[test]
fn a_click_in_a_mouse_reporting_pane_focuses_it() {
    let mut app = an_app();
    assert!(app.split_pane(SplitAxis::Vertical), "the cut was made");
    let bands = app.pane_bands(WINDOW);
    assert_eq!(bands.len(), 2, "two panes");
    let (first, first_band) = bands[0];
    let (second, _) = bands[1];

    // The first pane is the program with the mouse (htop), the second has the
    // keyboard; clicking the first must move it.
    // The **program's own output** turns mouse reporting on; feed it while the
    // first pane is active, then give the keyboard back to the second.
    assert!(app.focus_pane(first));
    app.active_session_mut()
        .expect("the first pane")
        .terminal_mut()
        .advance(b"\x1b[?1006h\x1b[?1000h");
    assert!(app.focus_pane(second));
    assert_eq!(
        app.active_pane_index(),
        Some(second),
        "the second pane has the keyboard before the click"
    );
    // The window's own hit map is what `pointer_route` asks whether the point is
    // the terminal; a test with no frame has none, and would route to the window.
    app.refresh_hits(WINDOW);
    let at = (
        first_band.x + first_band.w * 0.5,
        first_band.y + first_band.h * 0.5,
    );
    assert!(
        app.on_pointer_press(emuterra_ui::mouse::Button::Left, at),
        "the program took the press"
    );
    assert_eq!(
        app.active_pane_index(),
        Some(first),
        "the clicked pane has the keyboard"
    );
    assert_eq!(
        app.write_targets_for(b"q"),
        vec![first],
        "the key goes to the clicked pane and not to its sibling"
    );
}

// ── Every split pane says who it is ─────────
//
// A quad of four identical prompts is four panes nobody can tell apart, and the
// tab's `Local +3` names only the one with the keyboard. These are the window's
// own tests of the identity header: what it says, where it is drawn, what it
// costs the grid, and what a screen reader is told.

/// The capture's own quad: two hosts (one dropped), a local shell and a serial
/// device, in **one** tab — the state `--demo-state pane-identity` builds.
fn a_quad_with_identities() -> TerminalApp {
    let mut app = an_app().with_demo_state("pane-identity");
    // A frame at the window's size first: the cut is made in the geometry the
    // window actually has, and the programs are resized to it.
    app.refresh_hits(WINDOW);
    app.perf.record_frame(std::time::Duration::from_millis(1));
    assert!(
        app.apply_pending_demo_state(),
        "the pane-identity demo state was not applied"
    );
    app
}

/// The rows a pane's grid has when its band is `band` and the header is `header`
/// pixels tall — the arithmetic the window's own `grid_size` does.
fn rows_of(band: emuterra_ui::chrome::Band, header: f32, app: &TerminalApp) -> u16 {
    let pad = ChromeConfig::from_settings(&settings())
        .terminal_padding
        .max(0.0);
    let (_, cell_h) = app.cell_size();
    let inner = (band.h - 2.0 * pad).max(0.0);
    (((inner - header).max(0.0) / cell_h).floor() as u16).max(1)
}

/// **Each of four panes names its own session**, outside the grid.
///
/// The identity is the session's — the alias and the user a host was dialled
/// with, the shell a local pane runs, the device a serial pane holds — and never
/// the tab's title, which a person may rename.
#[test]
fn four_panes_each_name_their_session() {
    let app = a_quad_with_identities();
    let headers = app.pane_headers(WINDOW);
    assert_eq!(headers.len(), 4, "four panes, four headers: {headers:?}");
    let texts: Vec<&str> = headers.iter().map(|h| h.text.as_str()).collect();
    assert!(
        texts.iter().any(|t| t.contains("admin@web-1")),
        "the host pane names its user and its alias: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.contains("db-1")),
        "the second host names its own alias: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.contains("COM3")),
        "the serial pane names its device: {texts:?}"
    );
    assert!(
        texts
            .iter()
            .any(|t| t.contains(&app.local_shell_name()) && !t.contains('@')),
        "the local pane names the shell it runs: {texts:?}"
    );
    // The dropped pane says so, and the live one does not.
    let dropped = headers
        .iter()
        .find(|h| h.text.contains("db-1"))
        .expect("the second host's header");
    assert!(dropped.disconnected, "the dropped pane is marked");
    assert!(
        dropped.text.contains("Disconnected"),
        "and says so in words: {:?}",
        dropped.text
    );
    // **Outside** the grid: the header's band is above the pane's cells, and the
    // cells start where the header ends.
    let drawings = app.pane_drawings(WINDOW);
    for header in &headers {
        let drawn = drawings
            .iter()
            .find(|d| d.pane == header.pane)
            .expect("the pane is drawn");
        assert!(
            (header.band.y + header.band.h - drawn.at.1).abs() < 0.01,
            "the grid starts below the header: {header:?} at {:?}",
            drawn.at
        );
        assert!(
            header.band.h > 0.0 && header.band.w > 0.0,
            "the header has a band of its own: {header:?}"
        );
    }
}

/// **The marker moves with the keyboard**, and it is not colour alone.
#[test]
fn the_active_marker_moves_with_the_keyboard() {
    let mut app = a_quad_with_identities();
    let before = app.pane_headers(WINDOW);
    let active: Vec<usize> = before
        .iter()
        .filter(|h| h.text.starts_with('\u{bb}'))
        .map(|h| h.pane)
        .collect();
    assert_eq!(active.len(), 1, "one pane is marked active: {before:?}");
    let first = active[0];
    let other = (0..app.pane_count())
        .find(|p| *p != first)
        .expect("another pane");

    assert!(app.focus_pane(other), "the keyboard moved");
    let after = app.pane_headers(WINDOW);
    let marked: Vec<usize> = after
        .iter()
        .filter(|h| h.text.starts_with('\u{bb}'))
        .map(|h| h.pane)
        .collect();
    assert_eq!(
        marked,
        vec![other],
        "the marker is on the pane the keyboard is in: {after:?}"
    );
    // The marker is **text**, so a picture in one colour still says which pane
    // has the keyboard.
    let inactive = after
        .iter()
        .find(|h| h.pane == first)
        .expect("the pane that lost the keyboard");
    assert!(
        !inactive.text.starts_with('\u{bb}'),
        "and the old pane lost it: {:?}",
        inactive.text
    );
}

/// **A single-pane tab has no header** — and loses no rows to one.
#[test]
fn a_single_pane_tab_has_no_header() {
    let mut app = an_app();
    app.refresh_hits(WINDOW);
    // A real product door that brings the session to the window's size, so the
    // rows compared below are the rows the pane draws and not the ones it was
    // born with.
    app.toggle_sidebar();
    assert!(
        app.pane_headers(WINDOW).is_empty(),
        "one pane, no header: {:?}",
        app.pane_headers(WINDOW)
    );
    let band = terminal_band(&app);
    let drawn = app.pane_drawings(WINDOW);
    let rows = drawn[0].snapshot.lines.len();
    let (_, cell_h) = app.cell_size();
    assert_eq!(
        rows,
        (band.h / cell_h).floor() as usize,
        "the whole band is the grid: no row was taken by a header"
    );
}

/// **The grid loses exactly the header's rows**, and the program is told.
///
/// The header's height comes from the grid metrics, so the rows a pane has are
/// the rows its band holds minus the header — and the PTY is resized to that
/// number, not to the band's.
#[test]
fn the_grid_rows_are_the_pane_height_minus_the_header() {
    let (mut app, resizes) = an_app_over_a_recording_transport();
    app.refresh_hits(WINDOW);
    assert!(app.split_into_four(), "the quad was cut");
    let header = app.pane_header_height();
    assert!(header > 0.0, "the header has a height");
    let bands = app.pane_bands(WINDOW);
    let drawings = app.pane_drawings(WINDOW);
    for (pane, band) in &bands {
        let drawn = drawings
            .iter()
            .find(|d| d.pane == *pane)
            .expect("the pane is drawn");
        let with_header = rows_of(*band, header, &app);
        let without = rows_of(*band, 0.0, &app);
        assert_eq!(
            drawn.snapshot.lines.len(),
            with_header as usize,
            "pane {pane}: the grid is the band minus the header"
        );
        assert_eq!(
            without - with_header,
            1,
            "pane {pane}: the header costs exactly one row of the grid"
        );
    }
    // The **program** was told: the last resize the recording transport took is
    // the grid the first pane draws, header and all.
    let told = resizes.lock().expect("the counter's lock").clone();
    let last = told.last().expect("the program was resized");
    let first = drawings
        .iter()
        .find(|d| d.pane == bands[0].0)
        .expect("the first pane");
    assert_eq!(
        *last,
        (first.snapshot.cols, first.snapshot.lines.len() as u16),
        "the PTY was resized to the grid the pane draws: {told:?}"
    );
}

/// **A screen reader hears the same words the header draws.**
#[test]
fn each_pane_is_named_for_a_screen_reader() {
    let mut app = a_quad_with_identities();
    let headers = app.pane_headers(WINDOW);
    assert_eq!(headers.len(), 4, "four panes to name: {headers:?}");
    let tree = app.a11y_snapshot(WINDOW);
    for header in &headers {
        let named = tree
            .update
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some(header.text.as_str()))
            .unwrap_or_else(|| panic!("no node is named {:?}", header.text));
        assert_eq!(
            named.1.role(),
            accesskit::Role::Pane,
            "the pane's node is a pane: {:?}",
            header.text
        );
    }
}
