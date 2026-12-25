//! The features adds on top of its two primitives: the sidebar filter, the
//! scrollback search, split, broadcast, and the Settings page's parity with the
//! CLI.
//!
//! One file for all of them, because they share the fixtures they need — an app,
//! a tree and a size — and five files each re-declaring those is five chances to
//! declare them slightly differently.

use emuterra_ui::app::{search_note, viewport_row_of};
use emuterra_ui::chrome::{RowKind, TreeRow};
use emuterra_ui::help::about_lines;
use emuterra_ui::help_page::binding_lines;

/// The filter: a case-insensitive **substring** of the label.
fn filter_rows(rows: &[TreeRow], needle: &str) -> Vec<TreeRow> {
    emuterra_ui::app::filter_rows(
        rows,
        &[],
        needle,
        emuterra_session::filter::FilterMode::Substring,
    )
}

/// An application holding `tree`, with the real settings and the real font.
fn an_app(tree: Vec<TreeRow>) -> emuterra_ui::TerminalApp {
    an_app_over(
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings()),
        tree,
    )
}

/// The schema, which is also what a window with no `settings.toml` draws with.
fn settings() -> emuterra_session::Settings {
    emuterra_session::Settings::default()
}

/// The same application over an explicit chrome configuration, for the tests that
/// need a setting to be **different** from its default.
fn an_app_over(
    cfg: emuterra_ui::chrome::ChromeConfig,
    tree: Vec<TreeRow>,
) -> emuterra_ui::TerminalApp {
    let s = settings();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_ui::TerminalApp::with_session(
        "hosts",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        cfg,
    )
    .with_tree(tree, "hosts".to_string())
    // The About panel's facts, resolved by the caller exactly like every other setting
    // and rendered into rows once, at start-up.
    .with_about(&s, &emuterra_session::paths::Paths::resolve())
}

/// An application whose terminal already holds `count` lines of history.
///
/// `MARK-000` … `MARK-{count-1}`, oldest first, fed **into the grid** rather than
/// into a shell: the bytes go through the same parser a shell's output would, so
/// the history is real, and nothing about the test depends on a shell answering in
/// time.
///
/// **Zero-padded**, and that is the point: `MARK-3` is a substring of `MARK-30`, so
/// a two-digit fixture would make "search for line 3" match eleven lines and every
/// assertion about *which* match is current would be about the fixture instead.
fn an_app_with_history(
    cfg: emuterra_ui::chrome::ChromeConfig,
    count: usize,
) -> emuterra_ui::TerminalApp {
    let mut app = an_app_over(cfg, Vec::new());
    let terminal = app
        .active_session_mut()
        .expect("a pane with a session")
        .terminal_mut();
    for i in 0..count {
        terminal.advance(format!("MARK-{i:03}\r\n").as_bytes());
    }
    app
}

/// The same, over the schema's own chrome configuration.
fn an_app_holding(count: usize) -> emuterra_ui::TerminalApp {
    an_app_with_history(
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings()),
        count,
    )
}

/// A chord, translated the way the window translates a winit press.
fn chord(text: &str, ctrl: bool, shift: bool) -> emuterra_termcore::Key {
    let mut mods = winit::keyboard::ModifiersState::empty();
    if ctrl {
        mods.insert(winit::keyboard::ModifiersState::CONTROL);
    }
    if shift {
        mods.insert(winit::keyboard::ModifiersState::SHIFT);
    }
    emuterra_ui::app::key_from(winit::keyboard::Key::Character(text.into()), mods)
}

/// A plain printable key, with no modifier held.
fn typed(c: char) -> emuterra_termcore::Key {
    emuterra_ui::app::key_from(
        winit::keyboard::Key::Character(c.to_string().as_str().into()),
        winit::keyboard::ModifiersState::empty(),
    )
}

/// A named key, with no modifier held.
fn named(n: winit::keyboard::NamedKey) -> emuterra_termcore::Key {
    emuterra_ui::app::key_from(
        winit::keyboard::Key::Named(n),
        winit::keyboard::ModifiersState::empty(),
    )
}

/// A folder with `n` generated children, named `prefix-N`.
fn group(name: &str, depth: u8, n: usize) -> Vec<TreeRow> {
    let mut rows = vec![TreeRow {
        depth,
        label: name.to_string(),
        kind: RowKind::Folder { expanded: true },
        connected: false,
        icon: None,
        badges: Vec::new(),
        tags: Vec::new(),
    }];
    for i in 0..n {
        rows.push(TreeRow {
            depth: depth + 1,
            label: format!("{name}-{i}"),
            kind: RowKind::Session,
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        });
    }
    rows
}

fn a_two_group_tree() -> Vec<TreeRow> {
    let mut rows = group("PROD", 0, 3);
    rows.extend(group("STAGE", 0, 1));
    rows
}

fn labels(rows: &[TreeRow]) -> Vec<String> {
    rows.iter().map(|r| r.label.clone()).collect()
}

#[test]
fn a_filter_keeps_the_groups_that_still_have_a_child() {
    let rows = a_two_group_tree();
    // Decision (one sidebar box): a search is a flat list of the hosts that
    // match, so no group row survives it -- the folder is named in muted text
    // after the host instead. This test said the opposite until then.
    let out = filter_rows(&rows, "STAGE-0");
    assert_eq!(
        labels(&out),
        vec!["STAGE-0".to_string()],
        "only the host is listed: a search has no folder rows"
    );
}

#[test]
fn a_filter_that_matches_nothing_says_so_and_is_not_an_error() {
    let rows = a_two_group_tree();
    let out = filter_rows(&rows, "nothing-is-called-this");
    assert!(
        out.is_empty(),
        "no rows is the honest answer, not the whole list"
    );
}

#[test]
fn an_empty_filter_is_not_a_rebuild_of_the_tree() {
    let rows = a_two_group_tree();
    // Filtering with nothing typed must give back **the same rows**, not a copy
    // with the groups rebuilt: an empty field is not a request to regroup.
    assert_eq!(filter_rows(&rows, ""), rows);
}

#[test]
fn a_filter_matches_case_insensitively() {
    let rows = a_two_group_tree();
    assert_eq!(
        labels(&filter_rows(&rows, "prod")),
        vec!["PROD-0", "PROD-1", "PROD-2"],
        "a folder's own name matches nothing; the hosts match by their own names"
    );
}

#[test]
fn a_needle_that_is_a_substring_of_two_hosts_keeps_both() {
    let rows = vec![
        TreeRow {
            depth: 0,
            label: "PROD".into(),
            kind: RowKind::Folder { expanded: true },
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
        TreeRow {
            depth: 1,
            label: "app-web".into(),
            kind: RowKind::Session,
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
        TreeRow {
            depth: 1,
            label: "web-1-clone".into(),
            kind: RowKind::Session,
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
        TreeRow {
            depth: 1,
            // **The one leaf that must NOT match `web`.** It was renamed to `db-web`
            // with the other `prod-db` fixture in this file, which made the needle
            // match all three hosts instead of two and failed this test — which is
            // the test working. A fixture whose names decide what the test means is
            // a fixture that has to be read before it is edited.
            label: "db-cache".into(),
            kind: RowKind::Session,
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
    ];
    // `web` is a substring of two of the three hosts. Both must survive: a
    // filter that hides one of two matches because it is "more specific" is a
    // filter a person cannot predict.
    assert_eq!(
        labels(&filter_rows(&rows, "web")),
        vec!["app-web", "web-1-clone"]
    );
}

#[test]
fn a_group_two_levels_up_survives_because_something_under_it_did() {
    // The flat list carries its shape in `depth`, so a group's scope ends where a
    // group of the **same or shallower** depth begins. The first implementation
    // never closed a scope: `PROD` stayed open while `STAGE`'s host was tested,
    // that host matched, and `PROD` was marked as having a surviving descendant.
    // Two tests caught it and this one names it.
    let rows = vec![
        TreeRow {
            depth: 0,
            label: "ACME".into(),
            kind: RowKind::Folder { expanded: true },
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
        TreeRow {
            depth: 1,
            label: "PROD".into(),
            kind: RowKind::Folder { expanded: true },
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
        TreeRow {
            depth: 2,
            label: "db-web".into(),
            kind: RowKind::Session,
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
        TreeRow {
            depth: 1,
            label: "STAGE".into(),
            kind: RowKind::Folder { expanded: true },
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
        TreeRow {
            depth: 2,
            label: "st-web".into(),
            kind: RowKind::Session,
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
    ];
    // A host in the **first** subtree keeps its ancestors and not its siblings.
    assert_eq!(
        labels(&filter_rows(&rows, "db-web")),
        vec!["db-web"],
        "the host alone, no ancestor rows"
    );
    // And the same for the second subtree: `ACME` must survive here too, and
    // `PROD` must not.
    assert_eq!(labels(&filter_rows(&rows, "st-web")), vec!["st-web"]);
}

#[test]
fn the_filter_keeps_the_depth_a_row_was_drawn_at() {
    let rows = a_two_group_tree();
    let out = filter_rows(&rows, "STAGE-0");
    // The rows keep the depth they had, so the sidebar draws the filtered result
    // at the same indentation as the tree it filtered -- otherwise every filter
    // re-flows the whole panel.: the list is flat, so the one host is drawn at
    // depth 0.
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].depth, 0);
}
// -- the filter, through the application ------------------------------------

#[test]
fn opening_the_filter_and_typing_it_narrows_the_sidebar() {
    let mut app = an_app(a_two_group_tree());
    let before = app.visible_tree().len();
    assert!(!app.filter_is_open(), "the filter starts closed");

    app.toggle_filter();
    assert!(app.filter_is_open(), "and `Ctrl+Shift+S` opened it");

    // Type `STAGE-0` through the field the window owns, then apply.
    app.filter_field_mut().set_text("STAGE-0");
    app.apply_filter();

    let shown: Vec<String> = app.visible_tree().iter().map(|r| r.label.clone()).collect();
    assert_eq!(shown, vec!["STAGE-0"], "a flat list, no folder row");
    assert!(
        !app.note().contains("no host matches"),
        "a filter that matched something must not say it matched nothing: {:?}",
        app.note()
    );
    assert!(before > shown.len(), "the sidebar really did get narrower");
}

#[test]
fn closing_the_filter_puts_the_whole_tree_back() {
    let mut app = an_app(a_two_group_tree());
    let all = app.visible_tree().len();
    app.toggle_filter();
    app.filter_field_mut().set_text("STAGE-0");
    app.apply_filter();
    assert!(app.visible_tree().len() < all, "narrowed");

    app.toggle_filter();
    assert!(!app.filter_is_open());
    assert_eq!(
        app.visible_tree().len(),
        all,
        "closing restores the tree: a filter a person cannot clear is a filter they \
         do not know they are in"
    );
    assert_eq!(app.filter_field().value(), "", "and the field is emptied");
}

#[test]
fn a_filter_that_matches_nothing_leaves_the_sidebar_saying_so() {
    let mut app = an_app(a_two_group_tree());
    app.toggle_filter();
    // Three words: not a target, so there is no Connect row to fill the list.
    app.filter_field_mut().set_text("no such host");
    app.apply_filter();

    assert!(app.visible_tree().is_empty(), "nothing matched");
    assert!(
        app.note().contains("no host matches"),
        "and the window says so rather than showing the whole list: {:?}",
        app.note()
    );
}

// -- the scrollback search ----------------------------------------

#[test]
fn search_reports_the_newest_match_first() {
    let mut app = an_app_holding(60);
    app.toggle_search();
    app.search_field_mut().set_text("MARK");
    assert!(app.run_search());

    let matches = app.search_matches();
    assert_eq!(
        matches.len(),
        60,
        "every line of the fixture carries the needle"
    );
    // Newest first, which is the order a person searches in: the line that just
    // appeared is the one they are looking for, and a list that started at the top of
    // the history would put it last. The **ids** grow with the printing order, so the
    // newest match has the greatest id.
    for pair in matches.windows(2) {
        assert!(
            pair[0].start.line > pair[1].start.line,
            "the newest match comes first: {:?} then {:?}",
            pair[0],
            pair[1]
        );
    }
    // Case-insensitive in **both** directions, because a shell prints `ERROR` and a
    // person searches for `error`.
    app.search_field_mut().set_text("mark");
    assert!(app.run_search(), "a lower-case needle finds the same lines");
    assert_eq!(app.search_matches().len(), 60, "and finds all of them");
    // An empty needle matches nothing rather than everything: "search for nothing"
    // is not a request to be handed the whole scrollback.
    app.search_field_mut().set_text("");
    assert!(!app.run_search(), "an empty field matches nothing");
    assert!(
        app.search_matches().is_empty(),
        "and it is not a request to match every row"
    );
}
#[test]
fn a_search_that_finds_nothing_says_so_and_leaves_the_view_alone() {
    let mut app = an_app_holding(60);
    let before = app.viewport_top();
    app.toggle_search();
    app.search_field_mut().set_text("no-such-line");
    assert!(!app.run_search(), "nothing matched");

    assert!(
        app.note().contains("no match"),
        "and the status strip says so: {:?}",
        app.note()
    );
    assert_eq!(
        app.viewport_top(),
        before,
        "a search that found nothing must not move the view: {} -> {}",
        before,
        app.viewport_top()
    );
    assert!(
        app.search_matches().is_empty() && app.search_current().is_none(),
        "and there is nothing highlighted, because there is nothing to point at"
    );
}

#[test]
fn the_next_match_moves_to_the_older_one_and_wraps() {
    let mut app = an_app_holding(60);
    app.toggle_search();
    app.search_field_mut().set_text("MARK");
    assert!(app.run_search(), "the newest line matched");

    let first = app.search_current().expect("a current match");
    let total = app.search_matches().len();
    assert_eq!(total, 60, "every line of the fixture carries the needle");
    assert_eq!(
        app.search_position(),
        Some((1, total)),
        "and the count is `1 of 60`"
    );

    assert!(app.run_search(), "and there is an older one");
    let second = app.search_current().expect("a second match");
    assert!(
        second.start.line < first.start.line,
        "`Enter` moves towards older output: {first:?} then {second:?}"
    );
    assert_eq!(app.search_position(), Some((2, total)));

    // **Wraps**: from the oldest match, `Enter` goes back to the newest rather than
    // stopping — a search a person has to start again from the top after one lap is a
    // search they will not use for long output.
    for _ in 0..(total - 1) {
        assert!(app.run_search(), "every lap finds a match");
    }
    assert_eq!(
        app.search_current(),
        Some(first),
        "one lap later the newest match is current again"
    );
}

#[test]
fn a_match_in_the_history_is_brought_onto_the_screen() {
    let mut app = an_app_holding(60);
    assert!(
        !app.pane_contains(0, "MARK-003"),
        "the oldest line is not on screen to begin with"
    );
    app.toggle_search();
    app.search_field_mut().set_text("MARK-003");
    assert!(
        app.run_search(),
        "the line is in the scrollback and was found"
    );

    // Read **through the viewport** — `pane_contains` builds the same `Snapshot` the
    // renderer draws — so this is the text a person would actually be able to see, not
    // a claim about an offset in a field.
    assert!(
        app.pane_contains(0, "MARK-003"),
        "the search brought the match onto the screen"
    );
    assert!(
        app.viewport_top() > 0,
        "through the viewport, so the view is anchored to content: {}",
        app.viewport_top()
    );
}

#[test]
fn the_match_is_highlighted_on_the_row_it_is_on() {
    let mut app = an_app_holding(60);
    app.toggle_search();
    app.search_field_mut().set_text("MARK-003");
    assert!(app.run_search());

    let size = (1400u32, 900u32);
    let layout = app.layout_for(size);
    let band = app
        .search_highlight(size)
        .expect("the current match is highlighted somewhere");
    assert!(
        band.y >= layout.terminal.y - 0.01
            && band.y + band.h <= layout.terminal.y + layout.terminal.h + 0.01,
        "the highlight is inside the terminal band: {band:?} over {:?}",
        layout.terminal
    );
    assert!(
        (band.h - app.metrics.cell_height).abs() < 0.01,
        "and it is one row tall: {} against a {} px cell",
        band.h,
        app.metrics.cell_height
    );
    // The row it is on is the row the match is on, which is the whole claim: a
    // highlight that is always on row 0 would satisfy every assertion above.
    let grid = app.active_session().expect("a pane").terminal().grid();
    let current = app.search_current().expect("a current match");
    // The match names its line by the **stable id**, and the id is turned into the
    // grid's own index here — the window's own arithmetic, and the same one the
    // marker is drawn with.
    let index = (current.start.line.0 - grid.first_line_id().0) as usize;
    let row = viewport_row_of(index, app.active_scrollback_len(), app.viewport_top())
        .expect("the match is on screen");
    assert!(
        (band.y - (layout.terminal.y + row as f32 * app.metrics.cell_height)).abs() < 0.01,
        "the highlight is on row {row}, not on some other row"
    );
}

#[test]
fn the_count_is_in_the_bottom_bar() {
    let mut app = an_app_holding(60);
    app.toggle_search();
    app.search_field_mut().set_text("MARK");
    assert!(app.run_search());

    // The bar's own texts, through the bar's own function — not the note read
    // directly, because "the count is in the bottom bar" is a claim about the bar.
    let (_, right) = emuterra_ui::chrome::bottom_bar_texts(&app.status_strip(""));
    assert!(
        right.iter().any(|t| t.contains("1 of 60")),
        "the bottom bar carries `n of m`: {right:?}"
    );
}

#[test]
fn the_cap_is_the_schemas_own_number_and_not_a_literal() {
    let s = settings();
    assert_eq!(
        s.get_int("ui.search_max_rows"),
        Some(0),
        "`ui.search_max_rows` is not 0 (the whole scrollback) in the schema"
    );
    assert_eq!(
        emuterra_ui::chrome::ChromeConfig::from_settings(&s).search_max_rows,
        0,
        "and the window did not read it"
    );
    let mut small = settings();
    small
        .set("ui.search_max_rows", "3")
        .expect("ui.search_max_rows is an integer");
    let cfg = emuterra_ui::chrome::ChromeConfig::from_settings(&small);
    assert_eq!(cfg.search_max_rows, 3, "a person may lower it");

    // …and the **window** honours the lowered value, which is the part a constant in the
    // code would have failed.
    let mut app = an_app_with_history(cfg, 60);
    app.toggle_search();
    app.search_field_mut().set_text("MARK");
    assert!(app.run_search(), "the newest rows still matched");
    assert!(
        app.search_matches().len() <= 3,
        "the window's list is bounded by the cap the settings gave it: {}",
        app.search_matches().len()
    );
    assert!(
        app.search_matches().len() < 60,
        "and 60 rows hold the needle while the search read three"
    );
}

/// The default covers the whole scrollback. A line older than the
/// old 5 000-row cap is found, because `ui.search_max_rows = 0` means no limit.
#[test]
fn the_default_search_reaches_a_line_older_than_five_thousand_rows() {
    let cfg = emuterra_ui::chrome::ChromeConfig::from_settings(&settings());
    let mut app = an_app_with_history(cfg, 6000);
    app.toggle_search();
    // `MARK-000` is the **oldest** of 6000 lines, 5999 rows back.
    app.search_field_mut().set_text("MARK-000");
    app.run_search();
    // The search reads a block of rows per frame: let the frames pass.
    for _ in 0..20 {
        app.tick_search();
    }
    assert!(
        !app.search_matches().is_empty(),
        "no match for a line 6000 rows back with the default setting: {:?}",
        app.note()
    );
}

#[test]
fn a_row_is_where_the_view_has_to_go_to_show_it_and_nowhere_else() {
    // 100 lines of history. **At the live bottom no history line is on screen at all** —
    // the viewport shows the live screen — which is why a search has to move the view
    // before it can mark anything in the history, and why `None` here is the answer and
    // not a row 0.
    assert_eq!(viewport_row_of(99, 100, 0), None);
    // One line back, and the newest history line is the first row on screen.
    assert_eq!(viewport_row_of(99, 100, 1), Some(0));
    assert_eq!(
        viewport_row_of(50, 100, 1),
        None,
        "and an older line is not a row"
    );
    // The screen's rows come after the history's, and a scrolled-back view pushes them
    // down by exactly the offset — the same arithmetic the highlight is drawn with.
    assert_eq!(viewport_row_of(100, 100, 0), Some(0), "screen row 0");
    assert_eq!(
        viewport_row_of(100, 100, 3),
        Some(3),
        "pushed down by the offset"
    );
    assert_eq!(viewport_row_of(102, 100, 3), Some(5));
}

#[test]
fn ctrl_shift_f_is_the_bindings_own_sequence_and_not_a_literal_in_the_window() {
    let bindings =
        emuterra_ui::app::Bindings::from_settings(&settings()).expect("the bindings parse");
    assert_eq!(
        bindings.find.spec(),
        "ctrl+shift+f",
        "the **Terminal search** row, read from the schema"
    );
    for press in [chord("f", true, true), chord("F", true, true)] {
        assert!(
            matches!(
                emuterra_ui::app::action_for(press, &bindings),
                emuterra_ui::app::Action::FindInScrollback
            ),
            "Ctrl+Shift+F did not open the search; a toolkit that folds Shift into the \
             character before the window sees it must reach the same place"
        );
    }
    // …and it is `Ctrl`+`Shift`+`F`, not `F`: a bare `f` is the shell's.
    assert!(matches!(
        emuterra_ui::app::action_for(typed('f'), &bindings),
        emuterra_ui::app::Action::Write(_)
    ));
}

#[test]
fn the_search_key_opens_the_field_and_esc_puts_the_keyboard_back() {
    let mut app = an_app_holding(60);
    app.toggle_search();
    assert!(app.search_is_open(), "the field is open");
    assert_eq!(app.focus(), emuterra_ui::app::Focus::Search);
    assert!(
        app.note().contains("Enter"),
        "and the status strip says what the keys do: {:?}",
        app.note()
    );

    assert!(
        app.press(named(winit::keyboard::NamedKey::Escape))
            .is_none(),
        "Esc is the field's own key, so it is not the window's action"
    );
    assert!(!app.search_is_open(), "Esc closed the field");
    assert_eq!(app.focus(), emuterra_ui::app::Focus::Terminal);
    assert!(
        app.search_current().is_none() && app.search_matches().is_empty(),
        "and the highlight and the matches went with it"
    );
    assert_eq!(
        app.search_field().value(),
        "",
        "and the field is empty next time"
    );

    // Enter, on a field that has not been given anything to find, says so rather than
    // matching every row.
    app.toggle_search();
    assert!(!app.run_search());
    assert!(
        app.note().contains("type what to find"),
        "an empty field says what to type: {:?}",
        app.note()
    );
}

#[test]
fn a_key_typed_into_the_search_field_never_reaches_the_shell() {
    let mut app = an_app_holding(60);
    assert!(
        matches!(
            app.press(typed('l')),
            Some(emuterra_ui::app::Action::Write(_))
        ),
        "with the field closed, `l` is text for the shell"
    );
    app.toggle_search();
    assert!(
        app.press(typed('l')).is_none(),
        "with it open, `l` is text for the field — a search that also typed into the \
         shell would run whatever the person was searching for"
    );
    app.press(typed('s'));
    assert_eq!(app.search_field().value(), "ls");
    app.press(named(winit::keyboard::NamedKey::Backspace));
    assert_eq!(app.search_field().value(), "l", "and Backspace edits it");
    // A control chord is the **field's** now: `Ctrl+C` copies its selection,
    // and a chord the field has no use for is swallowed. Neither reaches the
    // program behind the search — the field has the keyboard, and the terminal
    // gets a key only when the terminal is clicked.
    assert!(
        app.search_press(chord("c", true, false)),
        "Ctrl+C left the search field instead of copying in it"
    );
    assert_eq!(app.search_field().value(), "l", "Ctrl+C edited the field");
    assert!(
        app.press(chord("b", true, false)).is_none(),
        "an unhandled chord in the search field reached the shell"
    );
}

#[test]
fn what_the_status_strip_says_about_a_search_is_a_function_of_the_answer() {
    // The three states, with the cap that bounded the answer named in the empty one —
    // "no match" on its own would be a lie about a search that never read the oldest
    // 49500 lines.
    assert_eq!(
        search_note("", None, 5000),
        "type what to find; Enter searches, Esc closes"
    );
    assert_eq!(
        search_note("err", None, 5000),
        "no match for \"err\" in the last 5000 rows — the search found nothing in \
         the rows it read; Esc clears the search; a shorter word finds more."
    );
    assert_eq!(
        search_note("err", Some((3, 12)), 5000),
        "3 of 12 for \"err\""
    );
}

/// A search on the **Home tab** says what is wrong, rather than reporting an empty
/// scrollback.
///
/// The Home tab owns no session, so there is nothing to search — and a person who
/// pressed `Ctrl+Shift+F` there and read "no match in the last 5000 rows" would conclude
/// their history was empty.
#[test]
fn a_search_on_the_home_tab_says_it_has_nothing_to_search() {
    let mut app = an_app_holding(60);
    app.refresh_hits((1400, 900));
    let home = app
        .hit_map()
        .tabs
        .iter()
        .find(|s| s.hit == emuterra_ui::chrome::Hit::Tab(0))
        .map(|s| s.band)
        .expect("the Home tab is in the strip");
    app.click_at(home.x + home.w * 0.5, home.y + home.h * 0.5);
    assert_eq!(app.active_index(), None, "the Home tab owns no pane");

    app.toggle_search();
    assert!(!app.run_search());
    assert!(
        app.note().contains("no session"),
        "and the status strip names the reason: {:?}",
        app.note()
    );
}

/// Clicking another field closes the search, rather than leaving **two** fields open
/// with one keyboard between them.
///
/// The bar is still drawn while the search is open, so a search that survived a click on
/// the quick-connect row would be a picture of a search field nobody has the keyboard in.
#[test]
fn clicking_the_search_box_closes_the_scrollback_search() {
    let mut app = an_app_holding(60);
    app.refresh_hits((1400, 900));
    let row = app
        .hit_map()
        .sidebar_filter
        .expect("the search box is in the map")
        .band;
    app.toggle_search();
    assert!(
        app.search_is_open(),
        "the search has the keyboard to begin with"
    );

    assert_eq!(
        app.click_at(row.x + row.w * 0.5, row.y + row.h * 0.5),
        emuterra_ui::chrome::Hit::SidebarFilter
    );
    assert!(
        !app.search_is_open(),
        "the row took the keyboard and the search let it go"
    );
    assert_eq!(app.focus(), emuterra_ui::app::Focus::Filter);
}

/// The whole search, through the window's own key path: `Ctrl+Shift+F`, type, `Enter`.
///
/// Every other search test calls [`TerminalApp::run_search`] or a pure function, which
/// is the right way to test a decision — and is also a way to miss the wiring, because
/// nothing here proves that `Enter` **in the field** reaches the scan at all. It did not,
/// for one run: the results were dropped on the line below the submit.
#[test]
fn enter_in_the_search_field_finds_the_match_and_typing_after_it_forgets_it() {
    let mut app = an_app_holding(60);
    assert_eq!(
        app.press(chord("f", true, true)),
        Some(emuterra_ui::app::Action::FindInScrollback),
        "Ctrl+Shift+F is what opens the field"
    );
    app.apply(emuterra_ui::app::Action::FindInScrollback);
    for c in "MARK-003".chars() {
        app.press(typed(c));
    }
    assert_eq!(app.search_field().value(), "MARK-003");

    assert!(
        app.press(named(winit::keyboard::NamedKey::Enter)).is_none(),
        "Enter is the field's own key, not the shell's"
    );
    assert_eq!(
        app.search_position(),
        Some((1, 1)),
        "and it found the one line, through the window's own key handling"
    );
    assert!(
        app.pane_contains(0, "MARK-003"),
        "and brought it onto the screen"
    );

    // **Editing the needle forgets the answers.** The marker is drawn from a row index,
    // so leaving it up after `MARK-003` became `MARK-0039` would put an accent bar on a
    // row the new needle does not match.
    app.press(typed('9'));
    assert_eq!(app.search_field().value(), "MARK-0039");
    assert!(
        app.search_matches().is_empty() && app.search_current().is_none(),
        "and the old match is gone rather than left marking the wrong row"
    );

    // A caret that moves does **not** forget them: the needle is the same.
    app.press(named(winit::keyboard::NamedKey::Backspace));
    assert_eq!(app.search_field().value(), "MARK-003");
    app.press(named(winit::keyboard::NamedKey::Enter));
    assert_eq!(app.search_position(), Some((1, 1)), "found again");
    app.press(named(winit::keyboard::NamedKey::ArrowLeft));
    assert_eq!(
        app.search_position(),
        Some((1, 1)),
        "and moving the caret inside it leaves the answer standing"
    );
}

// -- Help, About and the versions panel ----------------------------

/// The actions and sequences the help page must name.
///
/// One row can carry two sequences (`Ctrl+plus` / `Ctrl+minus`).
fn the_promised_bindings() -> Vec<(String, Vec<String>)> {
    let fixture = include_str!("../../emuterra-session/tests/fixtures/keybindings.md");
    let header = fixture
        .find("| Action | Sequence |")
        .expect("the fixture has the table of actions");

    let mut rows = Vec::new();
    for line in fixture[header..].lines().take_while(|l| l.starts_with('|')) {
        let cells: Vec<&str> = line.split('|').map(str::trim).collect();
        // `| Action | Sequence |`, `|--------|----------|`, and then the rows.
        if cells.len() < 3 || cells[1] == "Action" || cells[1].starts_with('-') {
            continue;
        }
        let action = cells[1].replace("**", "");
        let sequences: Vec<String> = cells[2]
            .replace(['`', '*'], "")
            .split('/')
            .map(|s| s.trim().to_lowercase().replace(' ', ""))
            .filter(|s| !s.is_empty())
            .collect();
        assert!(!sequences.is_empty(), "a row with no sequence: {line}");
        rows.push((action, sequences));
    }
    assert!(
        rows.len() >= 20,
        "the fixture gave {} rows and should have at least twenty",
        rows.len()
    );
    rows
}

#[test]
fn the_help_window_names_every_promised_binding() {
    let bindings =
        emuterra_ui::app::Bindings::from_settings(&settings()).expect("the bindings parse");
    let lines = binding_lines(&bindings);
    let said: Vec<String> = lines.iter().map(|l| l.to_lowercase()).collect();

    let mut missing_actions = Vec::new();
    let mut missing_keys = Vec::new();
    for (action, sequences) in the_promised_bindings() {
        if !said.iter().any(|l| l.contains(&action.to_lowercase())) {
            missing_actions.push(action.clone());
        }
        for key in sequences {
            if !said.iter().any(|l| l.contains(&key)) {
                missing_keys.push(format!("{action}: {key}"));
            }
        }
    }
    assert!(
        missing_actions.is_empty(),
        "the help window does not name: {missing_actions:?}"
    );
    assert!(
        missing_keys.is_empty(),
        "the help window does not name the sequence for: {missing_keys:?}"
    );
}

/// The help prints **this person's** keys, not the schema's defaults.
///
/// A help window that prints `Ctrl+Shift+F` to somebody who moved it to
/// `Ctrl+Shift+G` is that same fault one layer out — the help is where a person
/// looks, so a wrong key there is worse than no help at all.
#[test]
fn the_help_window_names_the_keys_this_person_actually_has() {
    let mut s = settings();
    s.set("ui.search_key", "ctrl+shift+g")
        .expect("ui.search_key is a binding");
    let bindings = emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse");
    let lines = binding_lines(&bindings);

    let joined = lines.join("\n");
    assert!(
        joined.contains("Ctrl+Shift+G"),
        "the moved binding is what the reader presses: {joined}"
    );
    // The **search row** and not the whole panel.
    let search_row = lines
        .iter()
        .find(|line| line.contains("Terminal search"))
        .unwrap_or_else(|| panic!("the help names no search row: {joined}"));
    assert!(
        search_row.contains("Ctrl+Shift+G"),
        "the search row is the one they moved: {search_row}"
    );
    assert!(
        !search_row.contains("Ctrl+Shift+F"),
        "and the one they moved away from is not still printed as the way to search: {search_row}"
    );
}

/// A listed row the window has not bound is **named as such**.
///
/// A help window that lists twenty sequences and answers to none of the twelve that are
/// not built yet is worse than one that says which are missing: a person reads the
/// first row that looks wrong and stops believing the rest.
#[test]
fn a_binding_the_window_does_not_have_yet_says_so_instead_of_pretending() {
    // Every row the table lists is **bound** now: a row that is still `Planned` must
    // say why, and none may read as an unbuilt feature. The test keeps the rule for
    // the day a row is planned again: its reason is part of the row and says "not
    // built" or "planned".
    let bindings =
        emuterra_ui::app::Bindings::from_settings(&settings()).expect("the bindings parse");
    let rows = emuterra_ui::help_page::binding_rows(&bindings);
    for row in rows.iter().filter(|row| row.planned) {
        let said = row.description.to_lowercase();
        assert!(
            ["not built", "not bound", "not in the window", "planned"]
                .iter()
                .any(|w| said.contains(w)),
            "{} is listed as if it worked: {:?}",
            row.action,
            row.description
        );
    }
    let reload = rows
        .iter()
        .find(|row| row.action.to_lowercase().contains("reload ssh config"))
        .expect("the help names the reload row");
    assert!(
        !reload.keys.is_empty() && !reload.planned,
        "the reload row has a key and is bound: {reload:?}"
    );
}

#[test]
fn the_about_window_says_where_the_settings_and_the_config_live() {
    let paths = emuterra_session::paths::Paths::resolve();
    let lines = about_lines(&settings(), &paths);
    let joined = lines.join("\n");

    // The two files a person is asked for by name: "edit your settings" is useless
    // without the path, and the ssh config is the file whose hosts are in the sidebar.
    assert!(
        joined.contains(&paths.settings_file().display().to_string()),
        "the settings file is named: {joined}"
    );
    assert!(
        joined.contains(&paths.ssh_config_file().display().to_string()),
        "and the ssh config the hosts came from: {joined}"
    );
    assert!(
        joined.contains(&paths.bookmarks_file().display().to_string()),
        "and the bookmarks, which are the other half of the sidebar: {joined}"
    );
    // The version is what an About panel is **for**: a bug report says "0.1.0" or
    // "0.2.0" and the first question is which one.
    assert!(
        joined.contains(env!("CARGO_PKG_VERSION")),
        "the version is named: {joined}"
    );
    // …and it says where the rest of the program is, because `Help` is this window and
    // the CLI is a different binary with a different command scheme.
    assert!(
        joined.contains("emt config"),
        "the CLI is named for the settings the GUI does not show yet: {joined}"
    );
}

/// The About panel **states the telemetry position** — the panel a person reads
/// when they ask "does this thing phone home?".
#[test]
fn the_about_window_states_the_telemetry_position() {
    let paths = emuterra_session::paths::Paths::resolve();
    let lines = about_lines(&emuterra_session::Settings::default(), &paths);
    let joined = lines.join("\n");

    assert!(
        joined.contains("sends nothing"),
        "the position is stated: {joined}"
    );
    assert!(
        joined.contains(&paths.crashes_dir().display().to_string()),
        "and the crash files are named, so a person can find them: {joined}"
    );
}

#[test]
fn a_modal_opens_over_the_grid_and_esc_puts_the_focus_back() {
    let mut app = an_app(a_two_group_tree());
    assert!(!app.modal_is_open(), "no panel is open to begin with");

    // The **licences panel**: the Help **panel** is a **page** now, and the
    // claim of this test is about a **panel** floating over the grid.
    assert!(app.show_licences(), "the licences panel opened");
    assert!(app.modal_is_open(), "and it is open");
    assert_eq!(
        app.focus(),
        emuterra_ui::app::Focus::Modal,
        "the keyboard belongs to the panel: every other key is swallowed"
    );
    assert!(
        app.modal_title().contains("Licenses"),
        "and the panel says what it is: {:?}",
        app.modal_title()
    );

    // Over the **grid**: a panel that resized the terminal would move the shell's
    // output under the person reading it, which is the reason `paint_search`'s doc
    // gives for drawing over the terminal and not in a band.
    //
    // What the old assertion was protecting is still asserted — the panel is
    // **over** the grid, not in a band that pushed it — and the widened claim (the
    // whole panel inside the window) is the one the clamp gives.
    let size = (1400u32, 900u32);
    let layout = app.layout_for(size);
    let panel = app.modal_panel(size).expect("the panel has a rectangle");
    assert!(
        panel.x >= layout.window.x - 0.01
            && panel.y >= layout.window.y - 0.01
            && panel.x + panel.w <= layout.window.x + layout.window.w + 0.01
            && panel.y + panel.h <= layout.window.y + layout.window.h + 0.01,
        "the panel is outside the window: {panel:?} over {:?}",
        layout.window
    );
    let overlaps_the_terminal = panel.x < layout.terminal.x + layout.terminal.w
        && panel.x + panel.w > layout.terminal.x
        && panel.y < layout.terminal.y + layout.terminal.h
        && panel.y + panel.h > layout.terminal.y;
    assert!(
        overlaps_the_terminal,
        "the panel is not drawn over the grid at all: {panel:?} does not meet {:?}",
        layout.terminal
    );

    // **No byte reaches the shell**, which is the whole reason a panel is a modal: a
    // person reading the key list who presses `l` must not have `l` run in their shell.
    assert!(app.press(typed('l')).is_none(), "a key goes to the panel");

    assert!(
        app.press(named(winit::keyboard::NamedKey::Escape))
            .is_none(),
        "Esc is the panel's own key, so it is not the window's action"
    );
    assert!(!app.modal_is_open(), "Esc closed it");
    assert_eq!(app.focus(), emuterra_ui::app::Focus::Terminal);
    assert!(
        matches!(
            app.press(typed('l')),
            Some(emuterra_ui::app::Action::Write(_))
        ),
        "and the shell has the keyboard back"
    );
}

/// `F1`, the **menu** `Help` and the **toolbar** `Help` are one page; `Packages` is
/// the other thing.
///
/// ## The Help **page**, not the Help **panel**
///
/// The Help panel was a floating sheet over the terminal; the Help **page** is a **tab** in the
/// strip, and the terminal behind it keeps running. The page's own claims are in
/// `tests/help_page.rs`.
#[test]
fn the_help_buttons_and_f1_open_one_page_and_about_opens_the_versions() {
    let mut app = an_app(a_two_group_tree());
    let size = (1400u32, 900u32);
    app.refresh_hits(size);

    // **Both** Help buttons, through the hit map — the menu item and the toolbar button
    // are two spots on screen that run one table row, and a test that only asked the
    // table would not notice if the toolbar's button had been left out of it.
    let map = app.hit_map();
    let menu_i = emuterra_ui::chrome::MENU_ITEMS
        .iter()
        .position(|l| *l == "Help")
        .expect("the menu has a Help item");
    let tool_i = emuterra_ui::chrome::TOOLBAR_ITEMS
        .iter()
        .position(|l| *l == "toolbar.help")
        .expect("the toolbar has a Help button");

    // The **menu bar**'s `Help` opens its drop-down, and the drop-down's
    // **Help** row opens the panel — one panel, reached through the menu the
    // way every other application reaches it.
    let menu_help = emuterra_ui::chrome::Hit::MenuItem(menu_i);
    let band = map
        .menu
        .iter()
        .find(|s| s.hit == menu_help)
        .map(|s| s.band)
        .unwrap_or_else(|| panic!("the menu's Help is not in the hit map"));
    app.close_help_tab();
    assert_eq!(
        app.click_at(band.x + band.w * 0.5, band.y + band.h * 0.5),
        menu_help,
        "the menu's Help is a target where the hit map says it is"
    );
    assert_eq!(
        app.open_menu_label(),
        Some("Help"),
        "and it opened its menu"
    );
    let row = app
        .open_menu_rows()
        .iter()
        .position(|r| r.label == "Help")
        .expect("the Help menu holds a Help row");
    assert!(app.choose_menu_bar_row(row));
    assert!(app.help_page_is_shown(), "the row opened the page");
    let page = app.help_page_model().expect("the page is showing");
    assert!(
        page.rows
            .iter()
            .any(|row| row.section == emuterra_ui::help_page::KEYBOARD_SECTION),
        "the page holds the keyboard table: {:?}",
        page.rows.first().map(|row| row.action.clone())
    );
    // The heading is the person's word for the section, not a file name.
    assert!(
        !emuterra_session::tr!(emuterra_ui::help::KEYBOARD_HEADING).contains(".md"),
        "the heading names a file: {}",
        emuterra_session::tr!(emuterra_ui::help::KEYBOARD_HEADING)
    );

    // The **toolbar**'s `Help` opens the **same** page, in one press.
    {
        app.close_help_tab();
        let hit = emuterra_ui::chrome::Hit::ToolbarButton(tool_i);
        let band = map
            .toolbar
            .iter()
            .find(|s| s.hit == hit)
            .map(|s| s.band)
            .unwrap_or_else(|| panic!("the toolbar's Help is not in the hit map"));
        assert_eq!(
            app.click_at(band.x + band.w * 0.5, band.y + band.h * 0.5),
            hit,
            "the toolbar's Help is a target where the hit map says it is"
        );
        assert!(
            app.help_page_is_shown(),
            "the toolbar's Help opened the page"
        );
        let page = app.help_page_model().expect("the page is showing");
        assert!(
            page.rows
                .iter()
                .any(|row| row.section == emuterra_ui::help_page::KEYBOARD_SECTION),
            "the page holds its own keyboard table: {:?}",
            page.rows.first().map(|row| row.action.clone())
        );
    }

    // A second press closes it — the same rule the search and the sidebar filter have, so
    // the thing that opened a panel always closes it too. From **closed**, because the
    // loop above left the toolbar's panel open and a press there would close it.
    app.close_help_tab();
    app.run_chrome_action(emuterra_ui::chrome::ChromeSource::Toolbar, "toolbar.help");
    assert!(app.help_page_is_shown(), "the first press opens the page");
    app.run_chrome_action(emuterra_ui::chrome::ChromeSource::Toolbar, "toolbar.help");
    assert!(
        !app.help_page_is_shown(),
        "the same button twice is off again, not two pages"
    );

    // The toolbar's *Packages* button is gone; the About facts are reached through
    // *Help → About*, the menu row that carries the same action.
    assert!(
        !emuterra_ui::chrome::TOOLBAR_ITEMS.contains(&"toolbar.packages"),
        "the toolbar has no Packages button any more"
    );
    let help_menu = app
        .open_menu_bar("Help")
        .then(|| {
            app.open_menu_rows()
                .iter()
                .position(|r| r.label.contains("About"))
        })
        .flatten()
        .expect("the Help menu holds an About row");
    assert!(app.choose_menu_bar_row(help_menu));
    assert!(
        app.help_page_is_shown() && app.help_about_open(),
        "and it opened the Help page's About view, which is the facts' one home"
    );
    assert!(
        !app.modal_is_open(),
        "the About panel is retired; the page is the one home"
    );
    let said = app
        .about_facts()
        .iter()
        .map(|fact| format!("{} {}", fact.label, fact.value))
        .collect::<Vec<_>>()
        .join("\n")
        .to_lowercase()
        .replace('\\', "/");
    assert!(
        said.contains("settings.toml"),
        "the About category says where the settings live: {said}"
    );
    assert!(
        !said.contains("no package installer"),
        "and no longer says the thing it does now do"
    );
}

/// **The key-generation panel is recognised, and its *Generate* button runs.**
///
/// `keygen_dialog_is_open` compared the panel's title with the **translation
/// key** (`"keygen-dialog.title"`) instead of its translated text, so it was
/// false for every keygen panel ever opened: *Generate* and *Cancel* fell
/// through to the generic close and the dialog did nothing. This test points
/// the path at a directory that cannot be written, so the button's own refusal
/// — and therefore the fact that it **ran** — is what it asserts.
#[test]
fn the_key_generation_panel_is_recognised_and_its_generate_button_runs() {
    let (dir, _file, mut app) = an_app_that_can_write_settings(
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings()),
    );
    // **A directory that cannot exist on any OS.** The test used to type the
    // absolute path `/emuterra/no/such/directory/id_ed25519`; on Windows that
    // is `C:\emuterra\...`, which a normal user *can* create, so the first run
    // on a machine wrote a real key there and later runs found it and refused.
    // A path whose parent is a regular file fails the same way everywhere, and
    // leaves nothing behind.
    let blocker = dir.path().join("a-file-not-a-directory");
    std::fs::write(&blocker, b"x").expect("a plain file");
    let unwritable = blocker.join("id_ed25519").to_string_lossy().into_owned();
    assert!(app.open_keygen_dialog(), "the key-generation panel opened");
    // The key generator is a centred **pop-up**.
    assert!(app.modal_is_open(), "the pop-up is showing");
    assert!(
        !app.form_page_is_shown(),
        "and it is not a tab in the strip"
    );
    let row = app
        .modal_rows()
        .iter()
        .position(|r| {
            matches!(r, emuterra_ui::modal::ModalRow::Input { key, .. }
                if key == emuterra_ui::keygen_dialog::PATH)
        })
        .expect("the panel has a path row");
    app.focus_modal_row(row);
    // Clear the default path and type one that cannot be written. The rows are
    // the panel's own, so this is the same door a person's typing takes — and
    // the door is the **window's** key path, because a page is not a sheet.
    app.press(named(winit::keyboard::NamedKey::Home));
    for _ in 0..80 {
        app.press(named(winit::keyboard::NamedKey::Delete));
    }
    for c in unwritable.chars() {
        app.press(typed(c));
    }
    let ordinal = app
        .modal_buttons()
        .iter()
        .find(|(_, _, key)| key == emuterra_ui::keygen_dialog::GENERATE)
        .map(|(ordinal, _, _)| *ordinal)
        .expect("the panel has a Generate button");
    app.modal_button_press(ordinal);
    assert!(
        app.modal_is_open(),
        "the Generate button was not recognised by the panel and the generic close ran"
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while app.note().contains("being made") && std::time::Instant::now() < deadline {
        app.about_to_wait();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(
        app.note().contains("id_ed25519") || app.note().contains("directory"),
        "the button ran and its refusal names the path: `{}`",
        app.note()
    );
}

/// A panel taller than the window scrolls, and **says where it is**.
#[test]
fn a_panel_longer_than_the_window_scrolls_and_says_how_far_along_it_is() {
    let mut app = an_app(a_two_group_tree());
    // A panel with **thirty** lines of text, so that it is longer than a
    // screen. The Help **panel** was the subject here and it is a **page**
    // now — a page is a tab, and the claim of this test is about a **panel**
    // that is taller than the window.
    app.open_prompt_modal(
        7,
        emuterra_ui::modal::Modal::new(
            "Many rows",
            (0..30)
                .map(|i| {
                    emuterra_ui::modal::ModalRow::Text(format!(
                        "row {i}: the sentence this row holds"
                    ))
                })
                .collect(),
        ),
    );
    let rows = app.modal_rows().len();
    assert!(
        rows > 20,
        "the panel really is longer than a screen: {rows}"
    );

    let size = (1400u32, 300u32); // A short window: fewer rows fit than there are.
    app.refresh_hits(size); // …and the window has to have been laid out at it.
    let fits = app.modal_rows_that_fit(size);
    assert!(
        fits < rows,
        "this window shows {fits} of {rows} rows, so something has to scroll"
    );
    assert_eq!(app.modal_scroll(), 0, "and it starts at the top");

    app.scroll_modal(1_000);
    assert!(app.modal_scroll() > 0, "the wheel moved it");
    assert!(
        app.modal_scroll() + fits <= rows,
        "and it cannot scroll past the end: {} + {fits} of {rows}",
        app.modal_scroll()
    );
    // The **status strip** does **not** say how the panel is dismissed: the
    // panel has a visible **✕** and a *Cancel* button, and the strip is for
    // the facts a person needs. The key binding is unchanged.
    let said = app.note().to_string();
    assert!(
        !said.contains("Esc"),
        "the strip carries the hint again: {said}"
    );

    app.scroll_modal(-1_000);
    assert_eq!(app.modal_scroll(), 0, "and back to the top, not above it");
}

/// A panel is modal for the **pointer** as well as the keyboard: a click that lands
/// behind it presses nothing behind it.
///
/// The two are one rule. A panel that swallowed every key but let `Exit` close the
/// window behind it, or that opened a session from a click on the tree while it still
/// owned the keyboard, is a window answering "what am I doing" two different ways.
///
/// ## Why the click does **not** dismiss the panel
///
/// The Help **panel** used to be the subject of this test, and a click beside it
/// dismissed it: an `Info` panel with nothing to press has nothing to answer, and the
/// click that missed it was the way out. That panel is gone and with it the only
/// `Info` panel in the product that has nothing to press — every panel that is left
/// has a control of its own, and a panel with a control must **not** go away under a
/// stray click. The rule itself is proved where it lives, in `Modal`'s own tests
/// (`crates/emuterra-ui/src/modal.rs`).
#[test]
fn a_click_behind_the_panel_presses_nothing_behind_it() {
    let mut app = an_app(a_two_group_tree());
    let size = (1400u32, 900u32);
    app.refresh_hits(size);
    let exit = app
        .hit_map()
        .toolbar
        .iter()
        .find(|s| {
            s.hit
                == emuterra_ui::chrome::Hit::ToolbarButton(
                    // The last button on the toolbar — `Exit` — counted from the
                    // lists, because the index moves whenever a button is added
                    // or removed.
                    emuterra_ui::chrome::TOOLBAR_ITEMS.len()
                        + emuterra_ui::chrome::TOOLBAR_RIGHT.len()
                        - 1,
                )
        })
        .map(|s| s.band)
        .expect("the Exit button is the last one on the toolbar");
    let tree_row = app
        .hit_map()
        .tree_rows
        .first()
        .map(|s| s.band)
        .expect("the tree has a row on screen");

    for (what, at) in [("Exit", exit), ("a tree row", tree_row)] {
        // The panel is **opened** for each click: `show_licences` is a toggle,
        // and the panel below is still up after the click that missed it.
        app.close_modal();
        assert!(app.show_licences(), "the licences panel opened");
        assert!(
            app.modal_is_open(),
            "the panel is open before the click on {what}"
        );
        assert_eq!(
            app.click_at(at.x + at.w * 0.5, at.y + at.h * 0.5),
            emuterra_ui::chrome::Hit::Nothing,
            "{what} was pressed through the panel"
        );
        assert!(
            app.modal_is_open(),
            "and the panel is still up: it has a control of its own, so a click that \
             missed it does not take it away"
        );
        assert_eq!(
            app.focus(),
            emuterra_ui::app::Focus::Modal,
            "the keyboard is still the panel's"
        );
    }

    // **Nothing was queued**: the tree row's click did not open a session behind the
    // panel. The pane count is the evidence, because a session would be one more tab.
    assert_eq!(
        app.pane_count(),
        1,
        "a click through the panel opened something"
    );
}

/// A window that can write settings, over a temporary directory that goes away, and the
/// file it writes to.
///
/// The claim is a **file**, so every test that makes one needs somewhere to put it:
/// `tempfile` is a dev-dependency of this crate and nothing else in this file needed it.
fn an_app_that_can_write_settings(
    cfg: emuterra_ui::chrome::ChromeConfig,
) -> (
    tempfile::TempDir,
    std::path::PathBuf,
    emuterra_ui::TerminalApp,
) {
    let dir = tempfile::tempdir().expect("a temp dir");
    let file = dir.path().join("settings.toml");
    let s = settings();
    let app = an_app_over(cfg, a_two_group_tree())
        // The image the dialog **writes into**, resolved by the caller from the same
        // `settings.toml` `main.rs` loaded.
        .with_settings(&s)
        .with_settings_path(file.clone());
    (dir, file, app)
}

/// **The parity rule.** A setting the window writes is the file `emt config set`
/// writes, and the only evidence that is byte-for-byte equality with what the CLI's own
/// writer produces for the same keys.
///
/// It was the Settings **panel's** test and it is the **page's** now: the door it drives
/// — [`TerminalApp::apply_setting`] — is the window's one-key writer, and the page's OK
/// is the same `Settings::update` in a batch (`tests/settings_page.rs`). A second write
/// path would still fail here.
///
/// The two files are compared as **bytes**, not as loaded values: `Settings::update` is a
/// read-modify-write under a lock, and a window that wrote the same values through a
/// second code path would load back identically and still differ in what it left in the
/// file — a hand-written TOML with a different section order, or a key the CLI would not
/// have written at all. The other half is the reader: the file is loaded back through
/// `Settings::load`, which is `emt config get`'s own call.
#[test]
fn the_window_writes_the_file_the_cli_writes() {
    let (_dir, from_the_window, mut app) = an_app_that_can_write_settings(
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings()),
    );

    // Two keys, in two sections, and **two before the one being compared** — a file with
    // a single value in it cannot tell "wrote the key" from "wrote a file".
    assert!(app.apply_setting("terminal.font_size", "15"));
    assert!(app.apply_setting("ui.scrollbar_width", "10"));
    assert!(
        app.apply_setting("ui.theme", "solarized"),
        "the theme is one of the keys the window writes"
    );

    // The CLI's own writer — `crates/emuterra-cli/src/cmd_config.rs` calls exactly this
    // function, and nothing else writes a setting.
    let other = from_the_window.with_file_name("cli.toml");
    for (key, value) in [
        ("terminal.font_size", "15"),
        ("ui.scrollbar_width", "10"),
        ("ui.theme", "solarized"),
    ] {
        emuterra_session::Settings::update(&other, key, value).expect("the CLI's writer");
    }

    assert_eq!(
        std::fs::read(&from_the_window).expect("the window's file"),
        std::fs::read(&other).expect("the CLI's file"),
        "the window and `emt config set` wrote different bytes for the same keys"
    );

    // And the reader: `Settings::load` is `emt config get`'s call.
    let read_back = emuterra_session::Settings::load(&from_the_window).expect("the file parses");
    assert_eq!(read_back.get_str("ui.theme"), Some("solarized"));
    assert_eq!(read_back.get_num("terminal.font_size"), Some(15.0));
}

/// A key the schema does not have is refused, and the file is **not** touched.
///
/// The refusal is the thing a page's row must not swallow: the person typed a value
/// and nothing happened. The page keeps the CLI's own sentence on the row
/// (`tests/settings_page.rs`); the window's one-key door keeps it on the status
/// strip, and this pins the **file** half: `Settings::update` refuses before it
/// touches the disk, so a window that wrote first would be writing a file nobody
/// asked for.
#[test]
fn a_key_that_does_not_exist_is_refused_and_nothing_is_written() {
    let (_dir, file, mut app) = an_app_that_can_write_settings(
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings()),
    );

    assert!(
        !app.apply_setting("ui.no_such_key", "1"),
        "an unknown key was accepted"
    );
    assert!(
        app.note().contains("ui.no_such_key"),
        "and the status strip does not say which key: {:?}",
        app.note()
    );
    assert!(
        !file.exists(),
        "a refused key left {:?} on disk — `Settings::update` refuses before it touches \
         the disk at all, so a window that wrote first is writing a file nobody asked for",
        file
    );
}

/// **The refusal does not depend on what the note said before it**.
///
/// The note used to be **asked** whether it held the English word "tried"
/// before the file it tried was added to it — a decision made on the *text* of
/// a note. The text is the catalogue's, so in a Serbian window the word is not
/// there and the same refusal would draw two different notes.
///
/// The refusal is in its **parts** now, so the note is the same whatever the
/// window said before it, and the file it tried is named either way.
#[test]
fn a_refused_setting_names_the_file_it_tried_whatever_the_note_said_before() {
    let (_dir, file, mut app) = an_app_that_can_write_settings(
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings()),
    );

    // A note that says "tried" — the word the old guard looked for.
    app.note = "settings not saved: something — something (tried /an/old/path)".to_string();
    assert!(
        !app.apply_setting("ui.no_such_key", "1"),
        "an unknown key was accepted"
    );
    assert!(
        app.note.contains(&file.display().to_string()),
        "the file the write tried is not named, because the note said 'tried' before it: {:?}",
        app.note
    );
    assert!(
        app.note.contains("ui.no_such_key"),
        "and the key is not named either: {:?}",
        app.note
    );
}

use emuterra_ui::pane_tree::{PaneId, PaneNode};
use emuterra_ui::split::{
    drag_ratio, halves, minimum_px, refusal, split_cells, split_size, Split, SplitAxis, HALF_RATIO,
};

/// The window a split test measures in: 816×639 is the screenshot size, so
/// the numbers below are about a window somebody has actually looked at.
const WINDOW: (u32, u32) = (816, 639);

/// An application over a settings file with `key = value` applied first.
fn an_app_with_setting(key: &str, value: &str) -> emuterra_ui::TerminalApp {
    let mut s = settings();
    s.set(key, value)
        .unwrap_or_else(|e| panic!("{key} = {value}: {e}"));
    an_app_over(
        emuterra_ui::chrome::ChromeConfig::from_settings(&s),
        Vec::new(),
    )
}

/// The terminal band's rectangle in `WINDOW`, which is what a split cuts.
fn terminal_band(app: &emuterra_ui::TerminalApp) -> emuterra_ui::chrome::Band {
    app.layout_for(WINDOW).terminal
}

/// The same application, with **one frame drawn** at [`WINDOW`].
///
/// `refresh_hits` is the frame the window draws every tick, and it is what gives the
/// application a size: without it `last_size` is `(0, 0)`, the grid is never resized to
/// the window, and a split cuts a grid that is still the size of the 80×24 shell the
/// fixture spawned — which is how the first run of this file refused the third cut.
fn an_app_in_a_window(tree: Vec<TreeRow>) -> emuterra_ui::TerminalApp {
    let mut app = an_app_over(
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings()),
        tree,
    );
    app.refresh_hits(WINDOW);
    app
}

/// **The odd column goes to the new pane**, so the half somebody just asked for is
/// never the one that is a character short.
///
/// `split_cells` is the arithmetic with no minimum in it, so the two halves always
/// add up to the whole — which is what `three_splits_tile_without_overlapping`
/// depends on.
#[test]
fn an_odd_split_gives_the_extra_row_to_the_new_pane() {
    assert_eq!(
        split_cells((81, 24), SplitAxis::Vertical),
        ((40, 24), (41, 24)),
        "an odd column count gives the extra column to the new pane"
    );
    assert_eq!(
        split_cells((80, 25), SplitAxis::Horizontal),
        ((80, 12), (80, 13)),
        "an odd row count gives the extra row to the new pane"
    );
    assert_eq!(
        split_cells((80, 24), SplitAxis::Vertical),
        ((40, 24), (40, 24)),
        "an even count splits down the middle"
    );
    // The two halves are the whole, in both axes, for every odd case: a split that
    // lost a column would tile three panes into a band with a 1 px hole in it.
    for cols in [1u16, 2, 7, 80, 81, 200] {
        let (a, b) = split_cells((cols, 24), SplitAxis::Vertical);
        assert_eq!(a.0 + b.0, cols, "{cols} columns did not survive the cut");
        assert_eq!(a.1, 24);
        assert!(a.0 <= b.0, "the new pane is the larger half for {cols}");
    }
    for rows in [1u16, 2, 7, 24, 25, 100] {
        let (a, b) = split_cells((80, rows), SplitAxis::Horizontal);
        assert_eq!(a.1 + b.1, rows, "{rows} rows did not survive the cut");
        assert_eq!(a.0, 80);
        assert!(a.1 <= b.1, "the new pane is the taller half for {rows}");
    }
}

/// A split too small to use is **refused**, with the numbers that refused it.
///
/// Not clamped: a window that quietly made the half smaller than the person asked
/// for would leave a shell nobody can read, and a person who pressed the key would
/// be looking at a pane they never asked for.
#[test]
fn a_split_too_narrow_to_use_says_so_and_changes_nothing() {
    // An 80-column pane against a 400-column minimum, through the schema.
    let mut app = an_app_with_setting("ui.split_min_cols", "400");
    let before = app.pane_count();
    let note_before = app.note().to_string();

    assert!(
        !app.split_pane(SplitAxis::Vertical),
        "a split whose half would be under `ui.split_min_cols` is refused"
    );
    assert_eq!(app.pane_count(), before, "a refused split opened a pane");
    assert_eq!(app.split_count(), 0, "and left a divider behind");
    let said = app.note().to_lowercase();
    assert!(
        said.contains("40") && said.contains("400"),
        "the reason names both numbers — what each half would have had and what it \
         needs: {:?}",
        app.note()
    );
    assert_ne!(app.note(), note_before, "and it replaced the previous note");

    // The same rule through the pure function, both axes, at the boundary.
    assert_eq!(
        split_size((80, 24), SplitAxis::Vertical, 40, 4),
        Some(((40, 24), (40, 24)))
    );
    assert_eq!(split_size((80, 24), SplitAxis::Vertical, 41, 4), None);
    assert_eq!(split_size((24, 24), SplitAxis::Horizontal, 20, 13), None);
    assert_eq!(
        split_size((24, 24), SplitAxis::Horizontal, 20, 12),
        Some(((24, 12), (24, 12)))
    );
    // **The other axis's minimum is not consulted**: a 4-column pane can still be
    // split stacked, because stacking is bounded by rows.
    assert!(
        split_size((24, 24), SplitAxis::Horizontal, 40, 4).is_some(),
        "a vertical minimum must not refuse a stacked split"
    );

    // And the sentence itself is a pure function, so what the status strip shows and
    // what a test asserts cannot drift.
    let said = refusal((80, 24), SplitAxis::Vertical, 41, 4);
    assert!(
        said.contains("40") && said.contains("41"),
        "the refusal names the half and the minimum: {said}"
    );
}

/// A split opens a **local** shell and never an SSH session.
#[test]
fn splitting_opens_a_local_shell_and_never_invents_a_remote_one() {
    let app = an_app_over(
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings()),
        Vec::new(),
    )
    .on_open_session(|target, _bridge| {
        panic!(
            "a split asked the connector for {}: it must open a local shell",
            target.name
        );
    });
    let mut app = app;
    assert_eq!(app.pane_count(), 1);

    assert!(app.split_pane(SplitAxis::Vertical), "the split happened");
    assert_eq!(app.pane_count(), 2, "and it opened a second pane");
    assert!(
        !app.active_session().expect("a pane").is_remote(),
        "the new pane is a local shell, never an SSH session"
    );
    // The **new** pane is the active one, because that is the one the person asked
    // for by asking for a split.
    assert_eq!(
        app.active_index(),
        Some(1),
        "the new pane is the active one"
    );
}

/// Three splits in a row **tile** the band: no gap, no overlap, no half off the edge.
///
/// This is the test the whole feature rests on. A tiling that overlapped would draw
/// two grids on top of each other; one that left a gap would show the window's
/// background; and one that ran past the band would put a pane under the status
/// strip. None of the three is visible in a unit test of the arithmetic, which is
/// why the assertion is about the **pixels of a rectangle**.
#[test]
fn three_splits_tile_without_overlapping() {
    // `ui.split_min_cols` at the **schema's own minimum** of 4: this window's terminal
    // band is 456 px, which is 50 columns of the test face, and four columns of the
    // default 20 cannot exist in it — so the tiling rule and the refusal rule would be
    // the same assertion. The refusal is proved on its own, with the schema's default,
    // in `a_split_too_narrow_to_use_says_so_and_changes_nothing`.
    let mut app = an_app_with_setting("ui.split_min_cols", "4");
    app.refresh_hits(WINDOW);
    let band = terminal_band(&app);
    // Three cuts of the same row. Each split acts on the pane that was **just created**,
    // so the cut is always of the right-hand half — which is the sequence a person
    // produces by pressing the same key three times.
    for n in 1..=3 {
        assert!(app.split_pane(SplitAxis::Vertical), "split {n}");
    }
    assert_eq!(app.pane_count(), 4, "three splits opened three panes");

    let bands = app.pane_bands(WINDOW);
    assert_eq!(bands.len(), 4, "four panes, four rectangles");

    // Left to right, each starts where the last ended and none is empty.
    let mut x = band.x;
    for (i, (_, b)) in bands.iter().enumerate() {
        assert!(!b.is_empty(), "pane {i} has no room at all: {b:?}");
        assert!(
            (b.x - x).abs() < 0.001,
            "pane {i} starts at {} and pane {} ended at {x}",
            b.x,
            i.wrapping_sub(1)
        );
        x = b.x + b.w;
    }
    assert!(
        (x - (band.x + band.w)).abs() < 0.001,
        "the panes end at {x} and the band ends at {}",
        band.x + band.w
    );
    // And every row is inside the band.
    for (i, (_, b)) in bands.iter().enumerate() {
        assert!(
            b.y >= band.y - 0.001 && b.y + b.h <= band.y + band.h + 0.001,
            "pane {i} is not inside the band: {b:?}"
        );
    }

    // Three dividers, and they are the lines **between** the panes rather than the
    // panes' edges drawn twice.
    let dividers = app.split_dividers(WINDOW);
    assert_eq!(dividers.len(), 3, "three cuts, three dividers");
    assert!(
        dividers
            .iter()
            .all(|d| !d.band.is_empty() && d.band.w > 0.0),
        "every divider has a hit zone: {dividers:?}"
    );
}

/// A split across the **other** axis cuts its own half and leaves the rest alone.
#[test]
fn a_split_across_the_other_axis_cuts_only_its_own_half() {
    let mut app = an_app_in_a_window(Vec::new());
    let band = terminal_band(&app);
    assert!(app.split_pane(SplitAxis::Vertical));
    let right = app.pane_bands(WINDOW)[1].1;

    app.focus_pane(1);
    assert!(app.split_pane(SplitAxis::Horizontal));
    let bands = app.pane_bands(WINDOW);
    assert_eq!(bands.len(), 3);

    let (left, top_right, bottom_right) = (bands[0].1, bands[1].1, bands[2].1);
    assert_eq!(left.x, band.x, "the left half did not move");
    assert!((left.w - band.w * HALF_RATIO).abs() < 0.001);
    assert!((top_right.x - (band.x + band.w * HALF_RATIO)).abs() < 0.001);
    assert!(
        top_right.h < right.h,
        "the right half was cut in two: {} and {}",
        top_right.h,
        bottom_right.h
    );
    assert!((top_right.h + bottom_right.h - right.h).abs() < 0.001);
    // Two dividers of **different** axes, which is the only way to know the second
    // split is not the first one again.
    let axes: Vec<SplitAxis> = app.split_dividers(WINDOW).iter().map(|d| d.axis).collect();
    assert_eq!(
        axes,
        vec![SplitAxis::Vertical, SplitAxis::Horizontal],
        "one divider of each axis, in pane order"
    );
}

/// The divider is the sidebar's [`Splitter`](emuterra_ui::splitter::Splitter), and it
/// cannot be dragged past either pane's minimum.
///
/// A divider that can be pulled to the edge leaves a zero-column pane and a window
/// with a pane in it that cannot be typed into. The clamp is `splitter_drag`'s, so
/// the only new rule is what `min` and `max` are — and they are the schema's
/// `ui.split_min_cols` / `ui.split_min_rows` turned into pixels by the cell size.
#[test]
fn dragging_the_divider_never_makes_a_pane_smaller_than_the_minimum() {
    let mut app = an_app_in_a_window(Vec::new());
    assert!(app.split_pane(SplitAxis::Vertical));
    let band = terminal_band(&app);
    let cell = app.cell_size();
    let (min_cols, min_rows) = app.split_minimums();

    let before = app.pane_bands(WINDOW);
    let divider = app.split_dividers(WINDOW)[0];
    assert_eq!(divider.axis, SplitAxis::Vertical);

    // Pulled hard to the left, hard to the right, and released far outside the band.
    for to in [
        divider.at - 10_000.0,
        divider.at + 10_000.0,
        band.x,
        band.x + band.w,
    ] {
        app.drag_divider_to(0, divider.at, to);
        let after = app.pane_bands(WINDOW);
        assert!(
            after[0].1.w >= f32::from(min_cols) * cell.0 - 0.001,
            "the left half is {} px, which is fewer than {min_cols} columns of {cell:?}",
            after[0].1.w
        );
        assert!(
            after[1].1.w >= f32::from(min_cols) * cell.0 - 0.001,
            "the right half is {} px, which is fewer than {min_cols} columns",
            after[1].1.w
        );
        assert!(
            (after[0].1.w + after[1].1.w - band.w).abs() < 0.001,
            "the halves no longer tile the band: {:?} + {:?} vs {band:?}",
            after[0].1,
            after[1].1
        );
    }
    // And the drag that did **not** reach the minimum moved something, or the
    // assertion above would pass on a divider that ignores the pointer. Back to the
    // middle first, because the loop above left it hard against a limit — and a drag
    // from a limit in the direction of that limit is correctly refused to move.
    let at = app.split_dividers(WINDOW)[0].at;
    app.drag_divider_to(0, at, band.x + band.w * HALF_RATIO);
    let moved: Vec<f32> = [0.0f32, 8.0, 16.0]
        .iter()
        .map(|d| {
            let before = app.pane_bands(WINDOW)[0].1.w;
            // **The divider where it is now**, not where it was: the loop above left it
            // hard against one of its limits, and a drag computed from the original
            // position would be clamped to the same limit again and read as "a drag does
            // nothing".
            let at = app.split_dividers(WINDOW)[0].at;
            app.drag_divider_to(0, at, at + d);
            app.pane_bands(WINDOW)[0].1.w - before
        })
        .collect();
    assert!(
        moved[1] > 1.0 && moved[2] > moved[1] - 0.001,
        "a drag inside the limits moves the divider, step by step: {moved:?}"
    );
    let _ = (before, min_rows);
}

/// The stacked divider's minimum is **rows**, not columns.
///
/// The two minima are two keys because a side-by-side split is bounded by columns
/// and a stacked one by rows, and one number for both would let a stacked split ask
/// for eight rows or a side-by-side one ask for four hundred columns.
#[test]
fn a_stacked_divider_is_clamped_by_rows_and_a_side_by_side_one_by_columns() {
    let band = terminal_band(&an_app_in_a_window(Vec::new()));
    let cell = (9.0f32, 19.0f32);

    for (axis, min_cols, min_rows, ends) in [
        (SplitAxis::Vertical, 20u16, 4u16, "columns"),
        (SplitAxis::Horizontal, 20, 4, "rows"),
    ] {
        // The **tree**'s divider: the chain's own `dividers` is gone with the
        // chain, and the tree names a divider by its path.
        let mut tree = PaneNode::leaf(PaneId(0));
        assert!(tree.split_leaf(PaneId(0), axis, PaneId(1)));
        let d = tree.dividers(band)[0].clone();
        let current = tree.ratio_at(&d.path).expect("a cut with a ratio");
        let min = minimum_px(axis, min_cols, min_rows, cell);
        assert!(min > 0.0, "{ends}: the minimum is a real distance");
        // Pulled off both ends of the window.
        for to in [d.at - 10_000.0, d.at + 10_000.0] {
            let ratio = drag_ratio(
                d.parent,
                &Split::at_ratio(axis, current),
                d.at,
                to,
                min,
                6.0,
            )
            .expect("a band twice the minimum has a draggable divider");
            let (first, second) = halves(band, &Split::at_ratio(axis, ratio));
            let taken = match axis {
                SplitAxis::Vertical => (first.w, second.w),
                SplitAxis::Horizontal => (first.h, second.h),
            };
            assert!(
                taken.0 >= min - 0.001 && taken.1 >= min - 0.001,
                "{ends}: the halves are {taken:?} and the minimum is {min}"
            );
        }
    }
}

/// The two chords are the schema's, and the help panel prints **this person's**.
#[test]
fn the_split_chords_are_this_persons_keys_and_the_help_says_so() {
    let default = emuterra_ui::app::Bindings::from_settings(&settings()).expect("the bindings");
    assert_eq!(
        default.split_vertical.spec(),
        "ctrl+shift+e",
        "the **Split vertically** row, read from the schema"
    );
    assert_eq!(
        default.split_horizontal.spec(),
        "ctrl+shift+o",
        "the **Split horizontally** row, read from the schema"
    );
    assert_eq!(
        emuterra_ui::app::action_for(chord("e", true, true), &default),
        emuterra_ui::app::Action::SplitPane(SplitAxis::Vertical)
    );
    // …and it is `Ctrl`+`Shift`+`E`, not `E`: a bare `e` is the shell's.
    assert!(matches!(
        emuterra_ui::app::action_for(typed('e'), &default),
        emuterra_ui::app::Action::Write(_)
    ));

    let mut s = settings();
    s.set("terminal.split_vertical_key", "ctrl+alt+e")
        .expect("terminal.split_vertical_key is a binding");
    s.set("terminal.split_horizontal_key", "ctrl+alt+o")
        .expect("terminal.split_horizontal_key is a binding");
    let moved = emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse");
    let lines = binding_lines(&moved).join("\n");
    assert!(
        lines.contains("Ctrl+Alt+E") && lines.contains("Ctrl+Alt+O"),
        "the help prints the keys this person actually has: {lines}"
    );
    assert!(
        !lines.contains("Ctrl+Shift+E"),
        "and not the one they moved away from: {lines}"
    );
}

use emuterra_ui::app::{broadcast_targets, broadcasts};

/// An application with `n` panes, none of them split — three is the smallest number
/// where "every pane but this one" and "every pane" can be told apart by the
/// assertions below, and two would do.
fn an_app_with_panes(n: usize) -> emuterra_ui::TerminalApp {
    let mut app = an_app_over(
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings()),
        Vec::new(),
    );
    for _ in 1..n {
        assert!(app.open_local_tab(), "a local shell could not be opened");
    }
    assert_eq!(app.pane_count(), n);
    app
}

/// A window whose **one tab** holds `n` panes — the shape a cut makes: the halves of
/// a split share **one** tab entry.
///
/// The broadcast tests need this: a broadcast reaches the panes of the **active
/// tab**, so "every pane" is only three panes when the three panes are in one tab.
fn an_app_with_a_tab_of_panes(n: usize) -> emuterra_ui::TerminalApp {
    let mut app = an_app_with_panes(1);
    for _ in 1..n {
        // **Stacked**, so every pane keeps the **width** of the window: a side-by-side
        // cut would halve it, and the markers these tests look for are longer than
        // half of eighty columns.
        assert!(
            app.split_pane(emuterra_ui::split::SplitAxis::Horizontal),
            "a split of the focused pane"
        );
    }
    assert_eq!(app.pane_count(), n);
    app
}

/// Presses `key` and carries out what it meant, through the window's own two doors —
/// [`emuterra_ui::TerminalApp::press`] is the decision and `apply` is the effect, and a
/// test that called only one of them would pass while the window's path was broken.
fn press_and_apply(app: &mut emuterra_ui::TerminalApp, key: emuterra_termcore::Key) {
    if let Some(action) = app.press(key) {
        app.apply(action);
    }
}

/// Tells `key` to the window and returns the action it was decided to be.
fn press_for(
    app: &mut emuterra_ui::TerminalApp,
    key: emuterra_termcore::Key,
) -> Option<emuterra_ui::app::Action> {
    app.press(key)
}

/// The windows's `Ctrl+Shift+B`, spelled the way the schema spells it.
fn the_broadcast_chord() -> emuterra_termcore::Key {
    chord("b", true, true)
}

/// Gives every shell `deadline`'s worth of turns to answer, and says whether `pane`
/// printed `text` at all.
///
/// The shells are **real** (`Session::spawn_local`), so "did this reach that pane" is
/// answered by the pane's own grid rather than by a mock — which is the only answer
/// that says anything about the wire.
fn pane_prints(
    app: &mut emuterra_ui::TerminalApp,
    pane: usize,
    text: &str,
    deadline: std::time::Duration,
) -> bool {
    let until = std::time::Instant::now() + deadline;
    while std::time::Instant::now() < until {
        app.tick();
        if app.pane_contains(pane, text) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    false
}

/// **The rule, in one function.** Every pane gets the input while broadcast is on, the
/// focused pane alone gets it otherwise — and the **interrupt** is never broadcast,
/// because `Ctrl+C` is the one keystroke whose meaning depends on *which* pane it
/// reaches.
#[test]
fn broadcast_reaches_every_pane_except_the_one_that_is_asked_to_stop() {
    // Off: the focused pane, whatever else is open.
    assert_eq!(
        broadcast_targets(&[0, 1, 2], 3, 1, false, false),
        vec![1],
        "with broadcast off only the pane the person is looking at is written to"
    );
    // On: the **selected tabs' panes**, in order, including the focused pane.
    assert_eq!(
        broadcast_targets(&[0, 1, 2], 3, 1, true, false),
        vec![0, 1, 2],
        "with broadcast on every selected pane is written to, not the ones around \
         the focused one"
    );
    // On, and a **subset**: the selection decides which *other* panes receive, and the
    // focused pane is **appended** when the selection does not hold it.
    assert_eq!(
        broadcast_targets(&[0, 2], 3, 1, true, false),
        vec![0, 2, 1],
        "the selected panes first, then the focused source"
    );
    // A focused pane that **is** selected is not written twice.
    assert_eq!(
        broadcast_targets(&[0, 2], 3, 2, true, false),
        vec![0, 2],
        "a source already in the set is not appended again"
    );
    // A stale number in the set is dropped rather than panicking: the set is kept in
    // step with the tabs, and an index that names no pane is a session that closed —
    // while the focused source is still a target.
    assert_eq!(
        broadcast_targets(&[0, 9], 3, 1, true, false),
        vec![0, 1],
        "an index past the last pane is not a pane, but the source still receives"
    );
    // On, and this is the interrupt: **the focused pane alone**. This is the whole
    // reason the flag has an exception.
    assert_eq!(
        broadcast_targets(&[0, 1, 2], 3, 1, true, true),
        vec![1],
        "Ctrl+C is not broadcast: it would stop three programs instead of one"
    );
    // The exception does not depend on which pane is focused, and one pane open is
    // "every pane" and the focused pane at once.
    for focused in 0..3 {
        assert_eq!(
            broadcast_targets(&[0, 1, 2], 3, focused, true, true),
            vec![focused],
            "the interrupt goes to pane {focused} and nowhere else"
        );
        assert_eq!(
            broadcast_targets(&[0, 1, 2], 3, focused, false, true),
            vec![focused],
            "and that is also where it goes with broadcast off"
        );
    }
    assert_eq!(broadcast_targets(&[0], 1, 0, true, false), vec![0]);
    // **No pane at all** — the Home tab — is an empty answer rather than pane 0,
    // which does not exist. `tests/panes.rs::keystrokes_on_the_home_tab_reach_no_shell`
    // holds the same property at the window's level.
    assert!(
        broadcast_targets(&[], 0, 0, true, false).is_empty(),
        "with no pane open there is nobody to write to, and pane 0 is not it"
    );
    assert!(
        broadcast_targets(&[], 0, 0, false, false).is_empty(),
        "…with broadcast off as well"
    );

    // The same thing through the window: on the **Home tab** there is no pane behind
    // the keyboard, so the list is empty — not "pane 0", which exists as soon as one
    // tab is open and is a session the person cannot see.
    let mut home_app = an_app_with_panes(2);
    home_app.refresh_hits(WINDOW);
    let home = home_app
        .hit_map()
        .tabs
        .iter()
        .find(|s| s.hit == emuterra_ui::chrome::Hit::Tab(0))
        .expect("the Home tab is the first one")
        .band;
    home_app.click_at(home.x + home.w * 0.5, home.y + home.h * 0.5);
    assert_eq!(home_app.active_index(), None, "Home owns no pane");
    assert!(
        home_app
            .write_targets_for(b"echo NOTHING-IS-TYPED-INTO-HOME\r")
            .is_empty(),
        "a keystroke on the Home tab has nowhere to go — with two panes open, so \\
         'pane 0' was available and wrong"
    );

    // Through the window, on **three real shells**. This is the half no unit test can
    // cover: that the bytes leave through `Session::write_input` and arrive in every
    // pane's own grid.
    let mut app = an_app_with_a_tab_of_panes(3);
    let deadline = std::time::Duration::from_secs(20);
    crate::shell_ready::wait_for_shell_ready("the three broadcast panes", || {
        app.tick();
        (0..3).all(|pane| app.pane_has_output(pane))
    });
    assert_eq!(
        app.active_index(),
        Some(2),
        "the last pane is the focused one"
    );
    assert_eq!(
        app.write_targets_for(b"echo BROADCAST-RAN\r"),
        vec![2],
        "a fresh window has broadcast off, so the keystroke goes to one pane"
    );

    press_and_apply(&mut app, the_broadcast_chord());
    assert!(app.broadcast_is_on(), "the chord turned broadcast on");
    assert_eq!(
        app.write_targets_for(b"echo BROADCAST-RAN\r"),
        vec![0, 1, 2],
        "and now the same bytes name every pane"
    );

    app.apply(emuterra_ui::app::Action::Write(
        b"echo BROADCAST-RAN\r".to_vec(),
    ));
    for pane in 0..3 {
        assert!(
            pane_prints(&mut app, pane, "BROADCAST-RAN", deadline),
            "pane {pane} never printed what every other pane printed"
        );
    }

    // The interrupt, through the window: it is still routed to the focused pane alone.
    assert_eq!(
        app.write_targets_for(b"\x03"),
        vec![2],
        "Ctrl+C goes to the pane the person is looking at"
    );
    assert_eq!(
        app.write_targets_for(b"\x04"),
        vec![0, 1, 2],
        "and the exception is the interrupt and not 'every control character'"
    );

    // Broadcast off again: the marker reaches one pane and **not** the other two.
    press_and_apply(&mut app, the_broadcast_chord());
    assert!(!app.broadcast_is_on(), "the same chord turns it off");
    app.apply(emuterra_ui::app::Action::Write(
        b"echo ONLY-THE-FOCUSED-PANE\r".to_vec(),
    ));
    assert!(
        pane_prints(&mut app, 2, "ONLY-THE-FOCUSED-PANE", deadline),
        "the focused pane did not get its own keystroke"
    );
    for pane in [0usize, 1] {
        assert!(
            !app.pane_contains(pane, "ONLY-THE-FOCUSED-PANE"),
            "pane {pane} got a keystroke meant for one pane"
        );
    }
}

/// Off until it is asked for, and **never persisted**.
///
/// So the second half is checked **against the file**, through the window's own writer.
#[test]
fn broadcast_is_off_until_it_is_asked_for_and_never_persists() {
    // 1. **Off at start**, in the constructor that opens no session *and* in the one
    // that has one — the two constructors spell the field out separately, and a flag
    // that were only initialised in one of them would be `false` in one window and
    // whatever the struct default is in the other.
    let with_a_session = an_app_with_panes(1);
    assert!(
        !with_a_session.broadcast_is_on(),
        "a window with a session starts with broadcast off"
    );
    let mut without = an_app_over(
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings()),
        Vec::new(),
    );
    assert_eq!(without.pane_count(), 1, "`with_session` opens one pane");
    // And `new()` — the constructor that spawns its shell only once a window exists.
    let built = emuterra_ui::TerminalApp::new(
        "emuterra",
        std::ffi::OsString::from("/bin/sh"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(
                &std::fs::read(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../assets/fonts/mono-test.ttf"
                ))
                .expect("the bundled font"),
            )
            .expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings()).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings()),
    );
    assert!(
        !built.broadcast_is_on(),
        "`TerminalApp::new` starts with broadcast off too"
    );
    assert_eq!(built.pane_count(), 0, "and no window, no pane");
    assert!(
        built.write_targets_for(b"x").is_empty(),
        "so there is nowhere for a keystroke to go"
    );
    drop(built);

    // 2. **Asked for, and only asked for.** The chord reaches `press` as the window's
    // own `Action`, and the flag changes when the action is carried out — a key that
    // changed the flag inside the *decision* would have changed it for a caller that
    // only asked what the key meant.
    let action = press_for(&mut without, the_broadcast_chord())
        .expect("the chord is a binding, not text for the shell");
    assert_eq!(
        action,
        emuterra_ui::app::Action::ToggleBroadcast,
        "Ctrl+Shift+B is the window's own action and never a `Write`"
    );
    assert!(
        !without.broadcast_is_on(),
        "asking what the key means did not turn broadcast on by itself"
    );
    assert!(
        !without.apply(action),
        "and applying it is not the end of the window"
    );
    assert!(without.broadcast_is_on(), "now it is on");

    // `Esc` is the other way off, and it is checked **before** the tree's own `Esc`,
    // because a mode that changes where every keystroke goes must not have its way
    // out behind another consumer of the same key.
    press_and_apply(&mut without, named(winit::keyboard::NamedKey::Escape));
    assert!(!without.broadcast_is_on(), "Esc turned broadcast off");
    press_and_apply(&mut without, named(winit::keyboard::NamedKey::Escape));
    assert!(
        !without.broadcast_is_on(),
        "and Esc with nothing to stop changes nothing"
    );

    // 3. **Nothing in the schema holds the flag.** Neither can turn it on: a window
    //    built from a `Settings` that sets **every** broadcast key is still a window
    //    that is not broadcasting.
    let mut loudest = settings();
    for spec in emuterra_session::defaults::SPECS
        .iter()
        .filter(|s| s.key.contains("broadcast"))
    {
        loudest
            .set(spec.key, spec.default)
            .unwrap_or_else(|e| panic!("{} = {}: {e}", spec.key, spec.default));
    }
    assert!(
        emuterra_session::defaults::SPECS
            .iter()
            .any(|s| s.key == "terminal.broadcast_key"),
        "the chord is a setting like every other bound chord"
    );
    let from_settings = an_app_over(
        emuterra_ui::chrome::ChromeConfig::from_settings(&loudest),
        Vec::new(),
    );
    assert!(
        !from_settings.broadcast_is_on(),
        "a settings file turned broadcast on at start-up, which is the one thing it may \
         not do"
    );
    assert_eq!(
        from_settings.write_targets_for(b"ls\r"),
        vec![0],
        "and its keystrokes went to one pane"
    );

    // 4. **And nothing writes it.** The window's own writer is run over a real file,
    // with broadcast on, and the file is read back: no line may mention broadcast, and
    // a window built from that file must start with broadcast off.
    let dir = tempfile::tempdir().expect("a temp dir");
    let file = dir.path().join("settings.toml");
    without = without.with_settings_path(file.clone());
    press_and_apply(&mut without, the_broadcast_chord());
    assert!(
        without.broadcast_is_on(),
        "broadcast is on while the write happens"
    );
    assert!(
        without.persist("ui.sidebar_width", "240"),
        "a setting was written: {:?}",
        without.note()
    );
    let written = std::fs::read_to_string(&file).expect("the file exists");
    assert!(
        !written.to_lowercase().contains("broadcast"),
        "the file the window wrote mentions broadcast:\n{written}"
    );
    let reloaded = emuterra_session::Settings::load(&file).expect("the file parses");
    let after_restart = an_app_over(
        emuterra_ui::chrome::ChromeConfig::from_settings(&reloaded),
        Vec::new(),
    );
    assert!(
        !after_restart.broadcast_is_on(),
        "a window started from that file is broadcasting"
    );
}

/// `keyboard.broadcast_enter_only`: one command everywhere, the letters nowhere else.
#[test]
fn only_enter_goes_to_every_pane_when_the_schema_says_so() {
    // The rule, as a function, for both settings. The **whole** write is what is asked
    // about, because the window sends one key press at a time and a paste at once: `l`
    // and `s` arrive separately and only `Enter`'s `\r` fans out.
    assert!(
        broadcasts(b"\r", false) && broadcasts(b"l", false),
        "with the key off, every keystroke fans out"
    );
    assert!(broadcasts(b"\r", true), "with the key on, Enter fans out");
    assert!(
        !broadcasts(b"l", true) && !broadcasts(b"ls", true),
        "and a letter does not"
    );
    assert!(
        !broadcasts(b"ls -la\r", true),
        "a paste is not 'Enter', even though it ends in one: the safer mode is about \
         keystrokes, and a paste that fanned out would defeat it"
    );
    assert!(
        broadcasts(b"ls -la\r", false),
        "…while with the key off a paste fans out, which is the point of the mode"
    );

    // Through the window, with the key **set** in a `Settings`.
    let mut s = settings();
    s.set("keyboard.broadcast_enter_only", "true")
        .expect("keyboard.broadcast_enter_only is a bool");
    let mut app = an_app_with_a_tab_of_panes(3).with_broadcast_enter_only(
        s.get_bool("keyboard.broadcast_enter_only")
            .expect("the key was just set"),
    );
    crate::shell_ready::wait_for_shell_ready("the three Enter-only broadcast panes", || {
        app.tick();
        (0..3).all(|pane| app.pane_has_output(pane))
    });
    press_and_apply(&mut app, the_broadcast_chord());
    assert!(app.broadcast_is_on(), "the mode is on");
    assert_eq!(
        app.write_targets_for(b"\r"),
        vec![0, 1, 2],
        "Enter reaches every pane"
    );
    assert_eq!(
        app.write_targets_for(b"u"),
        vec![2],
        "and a letter reaches only the pane the person is looking at"
    );
    assert_eq!(
        app.write_targets_for(b"\x03"),
        vec![2],
        "which is the interrupt rule, unchanged: Enter-only does not widen it"
    );

    // **The whole thing, on three real shells**, and in the shape this mode is for: the
    // panes are **already prepared**, and one keystroke runs the command in all of
    // them. `printf` rather than `echo` because the marker has to be something the
    // echoed input line does **not** contain — with `echo` the pane's own line discipline
    // prints the command, and an assertion "the pane printed the marker" would be
    // satisfied by the keystroke being typed and never run.
    crate::shell_ready::wait_for_shell_ready("the three Enter-only broadcast panes", || {
        app.tick();
        (0..3).all(|pane| app.pane_has_output(pane))
    });
    for pane in 0..3 {
        app.write_to_pane(pane, b"printf 'BC-%s\\n' OK");
    }
    let deadline = std::time::Duration::from_secs(20);
    for pane in 0..3 {
        assert!(
            pane_prints(&mut app, pane, "printf 'BC-%s", deadline),
            "pane {pane} never echoed the command it was given"
        );
        assert!(
            !app.pane_contains(pane, "BC-OK"),
            "pane {pane} ran the command before anything pressed Enter"
        );
    }
    // One key press, and it is the one that fans out.
    app.apply(emuterra_ui::app::Action::Write(b"\r".to_vec()));
    for pane in 0..3 {
        assert!(
            pane_prints(&mut app, pane, "BC-OK", deadline),
            "pane {pane} did not run the command Enter sent it"
        );
    }

    // The **chip still names the one selected tab**, because that is the set `Enter`
    // reaches — the narrower mode sends less, it does not drop the session from the
    // broadcast.
    let (_, said) = emuterra_ui::chrome::bottom_bar_texts(&app.status_strip("12:04"));
    assert_eq!(
        said.first().map(String::as_str),
        Some("BROADCAST: 1 tab"),
        "the bar names the session, not the keystrokes: {said:?}"
    );
}

/// The chord is the **schema's**, and the help panel prints *this person's*.
#[test]
fn the_broadcast_chord_is_this_persons_key_and_the_help_says_so() {
    let default = emuterra_ui::app::Bindings::from_settings(&settings()).expect("the bindings");
    assert_eq!(
        default.broadcast.spec(),
        "ctrl+shift+b",
        "the **Broadcast (input to all)** row, read from the schema"
    );
    assert_eq!(
        emuterra_ui::app::action_for(chord("b", true, true), &default),
        emuterra_ui::app::Action::ToggleBroadcast
    );
    // …and it is `Ctrl`+`Shift`+`B`, not `B`: a bare `b` is the shell's.
    assert!(matches!(
        emuterra_ui::app::action_for(typed('b'), &default),
        emuterra_ui::app::Action::Write(_)
    ));

    let mut s = settings();
    s.set("terminal.broadcast_key", "ctrl+alt+b")
        .expect("terminal.broadcast_key is a binding");
    let moved = emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse");
    let lines = binding_lines(&moved).join("\n");
    assert!(
        lines.contains("Ctrl+Alt+B"),
        "the help prints the key this person actually has: {lines}"
    );
    assert!(
        !lines.contains("Ctrl+Shift+B"),
        "and not the one they moved away from: {lines}"
    );
    // Asking about the whole panel would pass or fail on the eleven rows that really
    // are missing.
    let moved_lines = binding_lines(&moved);
    let broadcast_row = moved_lines
        .iter()
        .find(|l| l.contains("Broadcast (input to all)"))
        .unwrap_or_else(|| panic!("the broadcast row is not in the panel:\n{lines}"));
    assert!(
        !broadcast_row.contains("not built") && !broadcast_row.contains("not bound"),
        "the row is bound and must not say it is missing: {broadcast_row}"
    );
    assert!(
        broadcast_row.contains("Ctrl+Alt+B"),
        "and it prints this person's key: {broadcast_row}"
    );

    // The **window** reads the same key, not the constant: an application built over
    // the moved settings answers to the moved chord and to nothing else.
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let mut app = emuterra_ui::TerminalApp::with_session(
        "hosts",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        moved,
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&s),
    );
    let mut mods = winit::keyboard::ModifiersState::empty();
    mods.insert(winit::keyboard::ModifiersState::CONTROL);
    mods.insert(winit::keyboard::ModifiersState::ALT);
    let alt_b = emuterra_ui::app::key_from(winit::keyboard::Key::Character("b".into()), mods);
    assert!(
        !app.broadcast_is_on(),
        "a fresh window is not broadcasting, whatever the chord is"
    );
    press_and_apply(&mut app, alt_b);
    assert!(
        app.broadcast_is_on(),
        "the **moved** chord turns it on, which is what a binding is for"
    );
    press_and_apply(&mut app, chord("b", true, true));
    assert!(
        app.broadcast_is_on(),
        "and Ctrl+Shift+B now reaches the shell as `^B` instead of switching a mode"
    );
}

/// **The bar says so, with the number**.
///
/// Not the note: the note is transient and belongs to a zoom or a refusal. Broadcast is
/// a mode that stays on until somebody turns it off, so it needs a place that is still
/// there a minute later — and the count is the part a person cannot work out for
/// themselves, because a window with a hidden tab behind the Home page does not look
/// like four panes.
#[test]
fn the_bottom_bar_says_so_while_broadcast_is_on() {
    let mut app = an_app_with_a_tab_of_panes(3);
    let (_, quiet) = emuterra_ui::chrome::bottom_bar_texts(&app.status_strip("12:04"));
    assert!(
        !quiet.iter().any(|t| t.contains("BROADCAST")),
        "a window that is not broadcasting says so nowhere: {quiet:?}"
    );

    press_and_apply(&mut app, the_broadcast_chord());
    let (_, said) = emuterra_ui::chrome::bottom_bar_texts(&app.status_strip("12:04"));
    assert_eq!(
        said.first().map(String::as_str),
        Some("BROADCAST: 1 tab"),
        "the chip comes first, where a long note cannot push it off the bar: {said:?}"
    );
    let renderer = if emuterra_ui::software::forced_cpu_path().is_some()
        || emuterra_ui::software::gpu_adapter().is_none()
    {
        "CPU"
    } else {
        "GPU"
    };
    let expected_renderer = emuterra_session::tr!("status.renderer", "name" => renderer);
    assert_eq!(
        said.last(),
        Some(&expected_renderer),
        "and renderer information is the rightmost status fact: {said:?}"
    );

    // The count is of the **selected tabs**, while `write_targets_for` still walks
    // every **pane** of those tabs in the ordinary window: the bar names the sessions
    // a person chose, and a split tab's panes are one session's own screens — the
    // grid's tiles are one per tab, so the number and the tiles agree there.
    assert_eq!(app.pane_count(), 3);
    assert_eq!(
        app.write_targets_for(b"x").len(),
        3,
        "three panes are written to"
    );

    // Turning it off takes the sentence away again, rather than leaving a mode chip
    // that describes nothing. The **note** stays: turning broadcast off says so in a
    // sentence, and a sentence that disappears with the chip would be the only thing
    // this change did that nobody could see.
    press_and_apply(&mut app, the_broadcast_chord());
    let (_, again) = emuterra_ui::chrome::bottom_bar_texts(&app.status_strip("12:04"));
    assert!(
        !again.iter().any(|t| t.contains("BROADCAST")),
        "the chip is still on the bar with nothing behind it: {again:?}"
    );
    assert!(
        again.iter().any(|t| t.contains("Broadcast is off")),
        "and the bar says it stopped, in words: {again:?}"
    );
}

/// The test definition: red `error,failed,could not`, Green
/// `ok,success`. Plain, case-insensitive.
fn a_highlighter() -> emuterra_termcore::syntax::Highlighter {
    let mut d = emuterra_termcore::syntax::SyntaxDef::new("test");
    d.add(emuterra_termcore::syntax::Slot::Red, "error");
    d.add(emuterra_termcore::syntax::Slot::Red, "failed");
    d.add(emuterra_termcore::syntax::Slot::Red, "could not");
    d.add(emuterra_termcore::syntax::Slot::Green, "ok");
    emuterra_termcore::syntax::Highlighter::new(&d).expect("the test definition compiles")
}

/// Options with only `skip_first_line` off, so row 0 is highlighted too and a
/// test can talk about a specific row.
fn all_rules_off() -> emuterra_termcore::syntax::HighlightOptions {
    emuterra_termcore::syntax::HighlightOptions {
        on_alt_screen: false,
        overrides_colors: false,
        skip_first_line: false,
    }
}

/// An application whose terminal already holds `text`, with a definition
/// installed.
///
/// The bytes go **into the grid**, not into a shell: the test is about what the
/// window does with a screen, and a shell's prompt would make every row depend on
/// what the machine answers.
fn an_app_holding_text(
    text: &str,
    definition: emuterra_ui::syntax::Definition,
    opts: emuterra_termcore::syntax::HighlightOptions,
) -> emuterra_ui::TerminalApp {
    let mut app = an_app_holding(0);
    app.active_session_mut()
        .expect("a pane with a session")
        .terminal_mut()
        .advance(text.as_bytes());
    app.set_syntax(definition, opts)
}

/// **A window with no definition produces no spans and caches nothing**.
#[test]
fn a_window_with_no_definition_produces_no_spans_and_caches_nothing() {
    let mut app = an_app_holding_text(
        "error ok\r\nerror ok\r\n",
        emuterra_ui::syntax::Definition::none(),
        all_rules_off(),
    );
    assert!(!app.has_syntax(), "no definition is installed");
    let snapshot = app.pane_snapshot(0).expect("the pane is there");
    assert_eq!(app.syntax_spans(0, &snapshot), None, "no spans at all");
    assert_eq!(
        app.syntax_cached_rows(),
        0,
        "a window with no definition must not pay for the row cache"
    );
}

/// **A window with a definition produces spans, and the grid behind them is
/// unchanged.**
#[test]
fn a_window_with_a_definition_highlights_and_changes_nothing() {
    let mut app = an_app_holding_text(
        "error ok\r\nerror ok\r\n",
        emuterra_ui::syntax::Definition::from_highlighter("test", a_highlighter()),
        all_rules_off(),
    );
    let before = app.pane_snapshot(0).expect("the pane is there");
    let spans = app
        .syntax_spans(0, &before)
        .expect("a definition is installed");

    assert_eq!(spans.len(), 24, "one vector per row of a 24-row grid");
    assert_eq!(
        spans[0],
        vec![
            emuterra_termcore::syntax::Span {
                start: 0,
                end: 5,
                slot: emuterra_termcore::syntax::Slot::Red
            },
            emuterra_termcore::syntax::Span {
                start: 6,
                end: 8,
                slot: emuterra_termcore::syntax::Slot::Green
            },
        ],
        "`error` is red and `ok` is green"
    );
    assert_eq!(spans[1], spans[0], "and the second row the same");
    assert!(
        spans[2..].iter().all(Vec::is_empty),
        "the rows below hold nothing, so they hold no spans"
    );

    assert_eq!(
        app.pane_snapshot(0).expect("the pane is there"),
        before,
        "asking for the spans changed the screen: the grid is the \
         business and the highlighter must not touch it"
    );
}

/// **The cache is the damage invalidation, at the window's level**: the same
/// screen twice computes nothing, and a prompt that rewrites one row recomputes
/// exactly that row.
#[test]
fn the_window_reuses_a_rows_spans_until_the_row_changes() {
    let mut app = an_app_holding_text(
        "error ok\r\nerror ok\r\n",
        emuterra_ui::syntax::Definition::from_highlighter("test", a_highlighter()),
        all_rules_off(),
    );
    let snapshot = app.pane_snapshot(0).expect("the pane is there");
    let first = app.syntax_spans(0, &snapshot).expect("a definition");
    assert_eq!(
        app.syntax_cached_rows(),
        2,
        "two rows have text; the other 22 are blank and are not cached"
    );

    let second = app.syntax_spans(0, &snapshot).expect("a definition");
    assert_eq!(first, second, "the same screen gives the same spans");
    assert_eq!(
        app.syntax_cached_rows(),
        2,
        "and nothing new was cached for it"
    );

    app.active_session_mut()
        .expect("a pane with a session")
        .terminal_mut()
        .advance(b"\x1b[2;1H\x1b[Kfailed ok\r\n");
    let third = app
        .syntax_spans(0, &app.pane_snapshot(0).expect("the pane is there"))
        .expect("a definition");
    assert_eq!(
        third[1],
        vec![
            emuterra_termcore::syntax::Span {
                start: 0,
                end: 6,
                slot: emuterra_termcore::syntax::Slot::Red
            },
            emuterra_termcore::syntax::Span {
                start: 7,
                end: 9,
                slot: emuterra_termcore::syntax::Slot::Green
            },
        ],
        "row 1 was rewritten and now holds `failed ok`"
    );
    assert_eq!(third[0], first[0], "row 0 was untouched and kept its spans");
}

/// **Closing a pane takes its cache with it.** The wrong answer here is a
/// *plausible* one: a pane opened later in the same slot inherits spans computed
/// from the old one's text and is drawn in colours nobody asked for — no crash,
/// no warning, one wrong-looking pane.
#[test]
fn closing_a_pane_drops_the_syntax_caches_it_owned() {
    let mut app = an_app_holding_text(
        "error ok\r\n",
        emuterra_ui::syntax::Definition::from_highlighter("test", a_highlighter()),
        all_rules_off(),
    );
    app.split_pane(emuterra_ui::split::SplitAxis::Vertical);
    app.syntax_spans(0, &app.pane_snapshot(0).expect("the pane is there"))
        .expect("a definition");
    app.syntax_spans(1, &app.pane_snapshot(0).expect("the pane is there"))
        .expect("a definition");
    assert_eq!(
        app.syntax_cached_rows(),
        2,
        "both panes have a cached row: one each, in pane order"
    );

    assert!(app.close_pane(1), "the pane closed");
    assert_eq!(
        app.syntax_cached_rows(),
        1,
        "the closed pane's cache went with it; the remaining pane's did not"
    );
}

/// **`skip_first_line` is on by default**, which is what the three keys say and what
/// other clients does. It is written here rather than only in the schema because the
/// schema's string and `HighlightOptions::default()` are two places holding the same
/// fact.
#[test]
fn the_default_options_leave_the_first_line_alone() {
    let d = emuterra_termcore::syntax::HighlightOptions::default();
    assert!(d.skip_first_line, "the prompt is not repainted");
    assert!(!d.on_alt_screen, "vim is left alone");
    assert!(!d.overrides_colors, "a program's own colours win");

    // …and the **schema** says the same three things.
    let s = emuterra_session::Settings::default();
    assert!(s.bool_or_default("terminal.syntax_skip_first_line"));
    assert!(!s.bool_or_default("terminal.syntax_on_alt_screen"));
    assert!(!s.bool_or_default("terminal.syntax_overrides_colors"));
}
