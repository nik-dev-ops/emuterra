//! A tab can be **closed**, and the `+` button opens a new one.
//!
//! ## What was broken, and why it is worth a file
//!
//! The close cross was **drawn on every tab** and clicking it **switched to the tab**.
//! A visible control that does something else is worse than no control: a person
//! closes a tab, watches the wrong pane appear, and concludes the application is
//! broken rather than that the control is a lie.
//!
//! The `+` button was drawn too, and did nothing at all.
//!
//! Three properties are pinned here, and each one has a way to be wrong that a test
//! that only checks "the count changed" would not notice:
//!
//!  1. **The cross and the tab are different targets**, and the cross's is the smaller
//!     one — so the pixel over the cross has to answer `TabClose`, not `Tab`.
//!  2. **Which tab becomes active**: the one that took the closed tab's place, not an
//!     arbitrary survivor.
//!  3. **What closing the last tab does** — and it no longer has one answer: with the
//!     Home tab on the window stays open on a start page, and with `ui.home_tab =
//!     false` it closes, as it always did. Both halves are asserted here rather than
//!     one of them being quietly dropped.
//!
//! ## The numbering this file has to keep straight
//!
//! Every helper below is written in terms of a **session index** and adds the Home
//! tab's one offset inside itself. So "close tab 1 of 3" reads here as it did before
//! the Home tab, and the offset appears in two documented places instead of in twenty
//! assertions where one of them would eventually be wrong.

use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::{self, layout, ChromeConfig, Tab};

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn bindings() -> emuterra_ui::app::Bindings {
    emuterra_ui::app::Bindings::from_settings(&emuterra_session::Settings::default())
        .expect("the default bindings parse")
}

fn cfg() -> ChromeConfig {
    ChromeConfig::from_settings(&emuterra_session::Settings::default())
}

const SIZE: (u32, u32) = (1400, 900);

/// An application with `n` sessions, every one a real local shell, and the **Home tab
/// on** — which is the shipped default (`ui.home_tab`).
///
/// `open_local_tab` rather than a constructor per pane, because that is the path a
/// person takes and a test that builds panes a way the window cannot is a test of the
/// test's own shortcut.
fn an_app_with(n: usize) -> TerminalApp {
    an_app_with_home(n, true)
}

/// The same window with `ui.home_tab` set to `home`.
///
/// The `false` case exists because "closing the last tab closes the window" is only
/// true while there is nothing else to show, and that is a **rule about the Home tab**,
/// not a law of windows. Asserting both halves is what stops the rule from being
/// quietly deleted and from being quietly generalised.
fn an_app_with_home(n: usize, home: bool) -> TerminalApp {
    let mut settings = emuterra_session::Settings::default();
    if !home {
        settings
            .set("ui.home_tab", "false")
            .expect("the schema has ui.home_tab");
    }
    let chrome = ChromeConfig::from_settings(&settings);
    let mut app = TerminalApp::with_session(
        "first",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the default bindings parse"),
        60,
        chrome,
    )
    .with_tree(chrome::session_tree(&["a-host".to_string()], None), "first");
    for i in 1..n {
        assert!(app.open_local_tab(), "tab {i} did not open");
        // Each new tab is named for its index, so "which one is active" is readable.
        app.retitle_active(&format!("tab-{i}"));
    }
    app.refresh_hits(SIZE);
    app
}

/// The **tab index** of session `n` in this window.
///
/// It asks the window rather than assuming `n + 1`, because the same helpers are used
/// for the `ui.home_tab = false` case where the offset is **zero** — and a constant
/// would quietly aim the `false` case's clicks one tab to the right of where the
/// crosses are.
///
/// This is the one place in this file where the Home tab's offset is written down.
fn tab_of_session(app: &TerminalApp, n: usize) -> usize {
    n + usize::from(app.home_tab())
}

/// The centre of the close cross on session `n`'s tab, read out of the click map.
fn close_cross(app: &TerminalApp, n: usize) -> (f32, f32) {
    // The map is held in a local first: `hit_map` returns an owned value, and reading
    // a field through a reference into a temporary does not outlive the statement.
    let map = app.hit_map();
    let hit = chrome::Hit::TabClose(tab_of_session(app, n));
    let band = map
        .tab_closes
        .iter()
        .find(|s| s.hit == hit)
        .unwrap_or_else(|| panic!("session {n}'s tab ({hit:?}) has no close cross"))
        .band;
    (band.x + band.w * 0.5, band.y + band.h * 0.5)
}

/// The centre of session `n`'s tab, deliberately **away** from its cross.
fn tab_body(app: &TerminalApp, n: usize) -> (f32, f32) {
    let map = app.hit_map();
    let hit = chrome::Hit::Tab(tab_of_session(app, n));
    let band = map
        .tabs
        .iter()
        .find(|s| s.hit == hit)
        .unwrap_or_else(|| panic!("session {n}'s tab ({hit:?}) has no band"))
        .band;
    (band.x + band.w * 0.25, band.y + band.h * 0.5)
}

/// A key press with no modifiers.
fn key(code: emuterra_termcore::KeyCode) -> emuterra_termcore::Key {
    emuterra_termcore::Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// A key press with the modifiers named.
fn chord(code: emuterra_termcore::KeyCode, ctrl: bool, shift: bool) -> emuterra_termcore::Key {
    emuterra_termcore::Key {
        code,
        shift,
        ctrl,
        alt: false,
    }
}

fn titles(app: &TerminalApp) -> Vec<Tab> {
    app.tab_titles()
}

#[test]
fn the_close_cross_and_the_tab_are_different_targets() {
    let app = an_app_with(3);

    assert_eq!(
        app.hit_map().tab_closes.len(),
        3,
        "every **session** tab carries a cross, not only the active one — a cross that appears \\
         on the active tab only cannot be aimed at without switching first, \\
         and the Home tab carries none at all"
    );
    assert!(
        !app.hit_map().spots().contains(&chrome::Hit::TabClose(0)),
        "the Home tab has a close cross: it is pinned and owns no session"
    );
    for i in 0..3 {
        let (cx, cy) = close_cross(&app, i);
        assert_eq!(
            app.hit_map().hit_test(cx, cy),
            chrome::Hit::TabClose(tab_of_session(&app, i)),
            "the pixel over session {i}'s cross answers for the cross"
        );
        let (bx, by) = tab_body(&app, i);
        assert_eq!(
            app.hit_map().hit_test(bx, by),
            chrome::Hit::Tab(tab_of_session(&app, i)),
            "the body of session {i}'s tab answers for the tab"
        );
    }
}

#[test]
fn the_cross_is_inside_its_own_tab_and_the_tab_is_bigger() {
    // The reason `hit_test` can tell them apart at all: the cross's target is smaller,
    // so it wins for its own pixels. If the target grew past the tab's, the cross
    // would cover the whole tab and the tab would become impossible to press.
    let app = an_app_with(2);
    let map = app.hit_map();
    // Only the tabs that **have** a cross, which with the Home tab on is every tab but
    // the first. Walking `map.tabs` and looking up `TabClose(i)` with the same `i`
    // would ask the Home tab for a cross it does not have, and `expect` would panic.
    for spot in &map.tab_closes {
        let i = match spot.hit {
            chrome::Hit::TabClose(i) => i,
            other => panic!("expected a close cross, got {other:?}"),
        };
        let tab = map
            .tabs
            .iter()
            .find(|s| s.hit == chrome::Hit::Tab(i))
            .expect("the tab the cross is on exists");
        let cross = spot.band;
        assert!(
            cross.x >= tab.band.x && cross.x + cross.w <= tab.band.x + tab.band.w,
            "the cross of tab {i} hangs off its tab: {cross:?} inside {:?}",
            tab.band
        );
        assert!(
            cross.w * cross.h < tab.band.w * tab.band.h,
            "tab {i}'s cross ({cross:?}) is not smaller than its tab ({:?}), so \\
             `hit_test`'s tie-break is not what makes them distinguishable",
            tab.band
        );
    }
}

#[test]
fn clicking_a_cross_closes_that_tab_and_leaves_the_others() {
    let mut app = an_app_with(3);
    assert_eq!(
        titles(&app).len(),
        4,
        "Home and three sessions: {:?}",
        titles(&app)
    );

    let (x, y) = close_cross(&app, 1);
    assert_eq!(
        app.click_at(x, y),
        chrome::Hit::TabClose(tab_of_session(&app, 1))
    );
    assert_eq!(app.pane_count(), 2, "one session went");
    let t = titles(&app);
    assert_eq!(
        t.iter()
            .map(|x| x.title.as_str())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>(),
        vec!["first", "tab-2"],
        "the wrong tab closed"
    );
    assert!(t[0].home, "and Home is untouched: {t:?}");
}

#[test]
fn closing_the_active_tab_shows_the_one_that_took_its_place() {
    // `min(index, len-1)`: closing tab 1 of 3 shows tab 2, because that is the pane
    // that used to sit to the right of the cross. "The next one along" and "the last
    // one" are different rules and a person who closes two tabs in a row can tell.
    let mut app = an_app_with(3);
    app.click_at(tab_body(&app, 1).0, tab_body(&app, 1).1);
    assert_eq!(app.active_index(), Some(1), "session 1 is showing");

    app.click_at(close_cross(&app, 1).0, close_cross(&app, 1).1);
    assert_eq!(app.pane_count(), 2);
    assert_eq!(
        app.active_index(),
        Some(1),
        "the pane that was to the right is now in the closed tab's place"
    );
    assert_eq!(
        titles(&app)[tab_of_session(&app, 1)].title,
        "tab-2",
        "and it is the one that is showing"
    );
}

#[test]
fn closing_a_tab_before_the_active_one_keeps_the_same_pane_showing() {
    // Closing tab 0 while tab 2 is showing must still show tab 2's **content**, which
    // is now at index 1. An implementation that leaves `active` alone shows whatever
    // slid into that slot — a different session, with the wrong name in the tab.
    let mut app = an_app_with(3);
    app.click_at(tab_body(&app, 2).0, tab_body(&app, 2).1);
    assert_eq!(app.active_index(), Some(2));

    app.click_at(close_cross(&app, 0).0, close_cross(&app, 0).1);
    assert_eq!(app.pane_count(), 2);
    assert_eq!(
        app.active_index(),
        Some(1),
        "the same pane, one index lower"
    );
    assert_eq!(
        titles(&app)[tab_of_session(&app, 1)].title,
        "tab-2",
        "and it is still the one being shown"
    );
}

#[test]
fn closing_the_last_tab_closes_the_window_only_when_there_is_nothing_else_to_show() {
    // ## This rule has **two** answers now, and that is the point
    //
    // A window with no tabs and no Home tab has no terminal to type into and no way to
    // get one back: the `+` button is drawn over the terminal area, and closing the
    // window is the only outcome that leaves no dead state. That was the rule before
    // the Home tab and it is still the rule when `ui.home_tab = false`.
    //
    // With Home **on** it is no longer true, and the other half is asserted below:
    // closing the last session leaves a start page with a *Start local terminal*
    // button on it, and a person who tidies their tabs is not asking to be logged out.
    let mut app = an_app_with_home(1, false);
    let (x, y) = close_cross(&app, 0);
    assert_eq!(app.click_at(x, y), chrome::Hit::TabClose(0));
    assert_eq!(app.pane_count(), 0, "no tabs are left");
    assert!(
        app.window_should_close(),
        "with `ui.home_tab = false` the click asked the event loop to close the window"
    );

    // And the shipped default, which is the other half of the same rule.
    let mut app = an_app_with(1);
    let (x, y) = close_cross(&app, 0);
    assert_eq!(app.click_at(x, y), chrome::Hit::TabClose(1));
    assert_eq!(app.pane_count(), 0, "no sessions are left");
    assert!(
        !app.window_should_close(),
        "the Home tab is still there with a start button on it, so closing the last \
         session must not throw the window away"
    );
    assert_eq!(app.active_tab(), 0, "Home is what is showing");
    assert_eq!(app.active_index(), None, "and it owns no pane");
}

#[test]
fn closing_a_tab_that_is_not_the_last_one_does_not_close_the_window() {
    let mut app = an_app_with(3);
    app.click_at(close_cross(&app, 0).0, close_cross(&app, 0).1);
    assert!(!app.window_should_close(), "two tabs are still open");
}

#[test]
fn closing_a_tab_that_does_not_exist_is_not_a_crash() {
    // The map is built from the panes, so an index out of range cannot arrive from a
    // click — but `close_pane` is public and a caller can pass one. Returning without
    // touching anything is the answer; panicking would take the window down for a
    // programming error that costs nothing.
    let mut app = an_app_with(2);
    let active_before = app.active_index();
    assert!(app.close_pane(9), "the window stays open");
    assert_eq!(app.pane_count(), 2, "and nothing was closed");
    assert_eq!(
        app.active_index(),
        active_before,
        "and the active pane is untouched — an index that does not exist must not \
         shift the one that does"
    );

    // The same question once the tabs really are gone. With the Home tab on, "no panes
    // left" is **not** "nothing left to show", and the answer says so — which is the
    // other half of the rule the test above pins from the click's side.
    assert!(
        app.close_pane(0),
        "one of two went, so the window stays open"
    );
    assert!(
        app.close_pane(0),
        "the last one went and Home is still there, so the window stays open"
    );
    assert_eq!(app.pane_count(), 0);
    assert!(
        app.close_pane(9),
        "with no panes left there is still the Home tab, and the answer says so"
    );

    // With `ui.home_tab = false` the very same calls report the other answer, which is
    // what this half of the test asserted before the Home tab existed.
    let mut app = an_app_with_home(2, false);
    assert!(app.close_pane(0), "one of two went");
    assert!(
        !app.close_pane(0),
        "the last one went and nothing is left to show, so the answer is 'close the \
         window' — as it was before the Home tab"
    );
    assert_eq!(app.pane_count(), 0);
    assert!(
        !app.close_pane(9),
        "with no tabs left there is nothing left to keep open, and the answer says so"
    );
}

#[test]
fn the_plus_button_opens_a_local_shell_in_a_new_tab() {
    let mut app = an_app_with(1);
    let plus = app
        .hit_map()
        .new_tab
        .expect("the strip has a new-tab button");
    let (x, y) = (
        plus.band.x + plus.band.w * 0.5,
        plus.band.y + plus.band.h * 0.5,
    );

    assert_eq!(app.click_at(x, y), chrome::Hit::NewTab);
    assert_eq!(app.pane_count(), 2, "the button opened a session");
    assert_eq!(app.active_index(), Some(1), "and it is the one being shown");
    assert_eq!(
        app.active_tab(),
        tab_of_session(&app, 1),
        "in a tab after Home"
    );
    // And it is a **live** shell, not an empty grid: a pane that was never given a
    // process has a grid too, so the grid alone is not evidence of a session.
    crate::shell_ready::wait_for_shell_ready("the new local tab shell", || {
        app.tick();
        app.pane_has_output(1)
    });
}

#[test]
fn the_close_tab_key_closes_the_active_tab() {
    use emuterra_termcore::KeyCode;
    use emuterra_ui::app::action_for;
    use emuterra_ui::app::Action;
    let b = bindings();
    // `Ctrl+W` alone is readline's backward-kill-word, so a terminal that took it
    // deleted a word out of the command line the person was halfway through typing.
    assert_eq!(
        b.close_tab.spec(),
        "ctrl+shift+w",
        "the default is its own chord and not the one readline already has"
    );
    assert_eq!(
        action_for(chord(KeyCode::Char('w'), true, true), &b),
        Action::CloseTab,
        "ctrl+shift+w is the close-tab binding, not a `Write` to the shell"
    );
    // …and `Ctrl+W` is now the **shell's**, which is the other half of the same change:
    // a person whose shell kills a word with it gets their word killed.
    assert!(
        matches!(
            action_for(chord(KeyCode::Char('w'), true, false), &b),
            Action::Write(v) if v == [0x17]
        ),
        "ctrl+w is readline's, and the window must not take it"
    );
    // And a plain `w` still reaches the shell — the binding must not eat it.
    assert!(
        matches!(
            action_for(key(KeyCode::Char('w')), &b),
            Action::Write(v) if v == b"w"
        ),
        "a plain w is text"
    );
}

#[test]
fn the_quit_binding_wins_over_the_close_tab_binding() {
    // If both specs were ever given the same sequence, `ctrl+w` would close a tab and
    // a person with three tabs open would have no key that closes the window. The
    // order in `action_for` is what prevents it, and this is the only thing that
    // checks the order.
    use emuterra_termcore::KeyCode;
    use emuterra_ui::app::Action;
    use emuterra_ui::app::{action_for, parse_binding, Bindings};
    let clash = Bindings {
        filter: emuterra_ui::app::parse_binding("ctrl+shift+s")
            .unwrap_or_else(emuterra_ui::app::Binding::never),
        overlay: parse_binding("f12").expect("f12 is a key"),
        quit: parse_binding("ctrl+w").expect("parses"),
        close_tab: parse_binding("ctrl+w").expect("parses"),
        zoom_in: parse_binding("ctrl+plus").expect("plus parses"),
        zoom_out: parse_binding("ctrl+minus").expect("minus parses"),
        zoom_reset: parse_binding("ctrl+0").expect("ctrl+0 parses"),
        find: parse_binding("ctrl+shift+f").expect("parses"),
        help: parse_binding("f1").expect("f1 parses"),
        split_vertical: parse_binding("ctrl+shift+e").expect("parses"),
        split_horizontal: parse_binding("ctrl+shift+o").expect("parses"),
        broadcast: parse_binding("ctrl+shift+b").expect("parses"),
        sidebar_toggle: parse_binding("ctrl+shift+j").expect("parses"),
        ..Default::default()
    };
    assert_eq!(
        action_for(chord(KeyCode::Char('w'), true, false), &clash),
        Action::Quit,
        "with both on ctrl+w the stronger promise — quit — must win"
    );
}

/// The `+` button is at the **right** end of the strip and must not sit on top of a
/// tab: a `+` that covers a tab's title is a tab you cannot press.
#[test]
fn the_plus_button_does_not_cover_any_tab() {
    let app = an_app_with(4);
    let map = app.hit_map();
    let plus = map.new_tab.expect("the strip has a new-tab button");
    for (i, tab) in map.tabs.iter().enumerate() {
        assert!(
            plus.band.x >= tab.band.x + tab.band.w,
            "the + at {:?} overlaps tab {i} at {:?}",
            plus.band,
            tab.band
        );
    }
}

/// The **tab cycle** moves along the strip's own order — the same order a click
/// on a tab uses — and it visits the **Home** tab, which is on the strip.
#[test]
fn the_tab_cycle_moves_along_the_same_tabs_a_click_does() {
    let mut app = an_app_with(3);
    // Home and three sessions.
    assert_eq!(app.tab_titles().len(), 4, "{:?}", app.tab_titles());

    // A click on the strip's second session shows the tab the strip puts it on.
    let (x, y) = tab_body(&app, 1);
    app.click_at(x, y);
    let clicked = app.active_tab();
    assert_eq!(
        clicked,
        tab_of_session(&app, 1),
        "the click showed another tab"
    );

    // The cycle reaches the **same** tab, and it reaches it by the same
    // arithmetic — so the cycle is not a second idea of what the strip is.
    app.select_tab(0);
    for _ in 0..clicked {
        app.cycle_tab(true);
    }
    assert_eq!(
        app.active_tab(),
        clicked,
        "the cycle and the click disagree about which tab is which"
    );

    // And the cycle visits the Home tab, which is the strip's first tab.
    app.select_tab(0);
    assert_eq!(app.active_tab(), 0, "the first tab is Home");
    app.cycle_tab(false);
    assert_eq!(
        app.active_tab(),
        app.tab_titles().len() - 1,
        "the cycle backwards from Home is the last tab, so it visits Home"
    );
}

/// The tab strip's geometry comes from the layout, so the cross has to be **inside**
/// the tab bar rather than spilling into the terminal above it.
#[test]
fn the_cross_is_inside_the_tab_bar() {
    let app = an_app_with(2);
    let l = layout(SIZE, &cfg());
    for spot in &app.hit_map().tab_closes {
        assert!(
            spot.band.y >= l.tab_bar.y && spot.band.y + spot.band.h <= l.tab_bar.y + l.tab_bar.h,
            "a close target at {:?} reaches outside the tab bar {:?}",
            spot.band,
            l.tab_bar
        );
    }
}

/// A tab's **middle** must not be its close button.
///
/// ## The defect this exists for
///
/// At the old minimum width of 48 px the cross's 20 px target spanned `w-24 .. w-4`
/// and the tab's centre `w/2` was inside it, so a tab at the minimum width was mostly
/// a close button — and a person aiming at the middle of a tab closed it. A test that
/// predates the cross caught it: `a_click_at_a_buttons_centre_returns_that_button`
/// answered `TabClose(1)` where it expected `Tab(1)`.
///
/// Written here as a property of **every** tab rather than left to the other file, so
/// the reason the minimum width is what it is is next to the code that uses it.
#[test]
fn the_middle_of_a_tab_is_the_tab_and_not_its_cross() {
    // Stated as the **invariant**, not as a fixture: a tab's centre is `w/2` and the
    // cross's target starts at `w - 24`, so the centre is clear of the cross exactly
    // when `w > 48`. That is a property of every width, and a test that has to build a
    // particular tab to reach it is a test whose premise can quietly stop holding.
    //
    // Two earlier versions got this wrong and both are worth recording:
    //
    //  * It used the names `an_app_with` gives ("first", "tab-1", …), which are all
    //    wide enough that the cross never reaches the middle — so it passed with the
    //    minimum width back at 48, the exact regression it exists to catch.
    //  * It then asserted "some tab is at the minimum width" as a premise, and with
    //    one-character names that assertion is false for a **single** tab (an active
    //    tab is `w + 4*px` wide and never reaches the minimum). So the test failed
    //    with "measuring nothing" instead of failing on the property — a false
    //    negative dressed as a failure.
    let mut app = an_app_with(4);
    // One-character names, so some tabs really are narrow. Session `i`, not tab `i`:
    // the Home tab is tab 0 and has no cross at all, so a loop over raw tab indexes
    // would spend its first iteration on a target that does not exist.
    for i in 0..4 {
        app.click_at(tab_body(&app, i).0, tab_body(&app, i).1);
        app.retitle_active("x");
    }
    app.refresh_hits(SIZE);
    let map = app.hit_map();
    assert_eq!(
        map.tabs.len(),
        5,
        "Home and the four sessions are on the strip"
    );
    assert_eq!(
        map.tab_closes.len(),
        4,
        "and there is one cross per session tab, none for Home"
    );

    for spot in &map.tab_closes {
        let i = match spot.hit {
            chrome::Hit::TabClose(i) => i,
            other => panic!("expected a close cross, got {other:?}"),
        };
        let tab = map
            .tabs
            .iter()
            .find(|s| s.hit == chrome::Hit::Tab(i))
            .expect("the tab the cross is on is on the strip");
        let cross = spot.band;
        assert!(
            tab.band.x + tab.band.w * 0.5 < cross.x,
            "tab {i} is {} px wide and its cross starts {} px in, so the middle is \
             the cross: tab {:?}, cross {cross:?}",
            tab.band.w,
            cross.x - tab.band.x,
            tab.band,
        );
        // And the same thing the way a person meets it.
        let (x, y) = (tab.band.x + tab.band.w * 0.5, tab.band.y + tab.band.h * 0.5);
        assert_eq!(
            map.hit_test(x, y),
            chrome::Hit::Tab(i),
            "aiming at the middle of tab {i} closes it"
        );
    }
}

/// And the cross must still be reachable on the **narrowest** tab — a minimum width
/// chosen for the tab's sake must not quietly make the cross unreachable too.
#[test]
fn the_cross_is_reachable_on_the_narrowest_tab() {
    let app = an_app_with(1);
    let map = app.hit_map();
    let tab = map
        .tabs
        .iter()
        .find(|s| s.hit == chrome::Hit::Tab(tab_of_session(&app, 0)))
        .expect("one session tab");
    let cross = map
        .tab_closes
        .iter()
        .find(|s| s.hit == chrome::Hit::TabClose(tab_of_session(&app, 0)))
        .expect("one cross");
    assert_eq!(
        map.hit_test(
            cross.band.x + cross.band.w * 0.5,
            cross.band.y + cross.band.h * 0.5
        ),
        chrome::Hit::TabClose(tab_of_session(&app, 0)),
        "the cross on the narrowest tab cannot be pressed: {:?} vs {:?}",
        cross.band,
        tab.band
    );
}

/// A tab is at least wide enough to be **read**, not only to be aimed at: a minimum
/// width below one character plus the cross would draw the title clipped to nothing.
#[test]
fn a_tab_is_wider_than_its_cross_plus_some_text() {
    let app = an_app_with(1);
    // `Band` copied out, not a reference into a temporary map: the arithmetic is two
    // subtractions and holding the map alive for them would be noise.
    let map = app.hit_map();
    let tab = map
        .tabs
        .iter()
        .find(|s| s.hit == chrome::Hit::Tab(tab_of_session(&app, 0)))
        .expect("one session tab")
        .band;
    let cross = map
        .tab_closes
        .iter()
        .find(|s| s.hit == chrome::Hit::TabClose(tab_of_session(&app, 0)))
        .expect("one cross")
        .band;
    let body_left_of_cross = cross.x - tab.x;
    assert!(
        body_left_of_cross >= 40.0,
        "only {body_left_of_cross} px of tab is left of its cross (tab {tab:?}, \
         cross {cross:?})"
    );
}

/// **Close all tabs** leaves the window open, on the Home tab, with no session
/// and no page left.
#[test]
fn closing_all_tabs_leaves_the_window_open_on_home() {
    let mut app = an_app_with(3);
    assert!(app.show_settings_page(), "the page opened");
    app.close_all_tabs();
    assert_eq!(app.pane_count(), 0, "a session survived");
    assert_eq!(app.tab_count(), 1, "only the Home tab is left");
    assert!(app.settings_tab_index().is_none(), "the page survived");
    assert!(
        !app.window_should_close(),
        "the window asked to close with its tabs"
    );

    // Again, with nothing left to close: it says so and still does not close.
    app.close_all_tabs();
    assert_eq!(app.tab_count(), 1);
    assert!(!app.window_should_close());
}

/// A window **without** a Home tab keeps one new shell, so it has something to
/// show and does not close.
#[test]
fn closing_all_tabs_without_a_home_tab_leaves_one_new_shell() {
    let mut app = an_app_with_home(3, false);
    app.close_all_tabs();
    assert_eq!(app.tab_count(), 1, "exactly one tab is left");
    assert_eq!(app.pane_count(), 1, "and it has a shell");
    assert_eq!(app.active_index(), Some(0), "which is the one showing");
    assert!(
        !app.window_should_close(),
        "the window asked to close with its tabs"
    );
}
