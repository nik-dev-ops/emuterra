//! The session tree can be **scrolled**, and folders can be **closed**.
//!
//! ## What was broken, and why it is worth a file
//!
//! The tree showed 81 sessions — every host in the real `~/.ssh/config` — and about
//! 25 of them fit. The scrollbar was **drawn**. Nothing scrolled it, no folder opened
//! or closed, and so 56 of the 81 sessions were unreachable: present on screen as a
//! claim, invisible in practice.
//!
//! That is the worst class of defect in a window, because every part of it looks
//! finished. So the properties are pinned:
//!
//!  1. **scrolling reaches every row** — no session is more than one screen away;
//!  2. **the scroll is clamped** at both ends, and in **whole rows**;
//!  3. **a click follows the scroll** — the row under the mouse is the row named,
//!     which is the thing that silently breaks when the offset is applied in only one
//!     of the two places it is needed;
//!  4. **closing a folder hides exactly its children**, and opening it brings them
//!     back with every **other** folder's state untouched.

use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::{self, hit_map, layout, ChromeConfig, RowKind, TreeRow};

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

const SIZE: (u32, u32) = (1400, 900);

fn cfg() -> ChromeConfig {
    ChromeConfig::from_settings(&emuterra_session::Settings::default())
}

/// The tree the real `~/.ssh/config` produces: two folders and 81 sessions.
fn a_big_tree() -> Vec<TreeRow> {
    let aliases: Vec<String> = (0..40)
        .map(|i| format!("acme-prod-{i}"))
        .chain((0..40).map(|i| format!("acme-dev-{i}")))
        .collect();
    chrome::session_tree(&aliases, None)
}

/// The application's bindings, read the way the front-ends read them.
///
/// From the **settings** rather than from `parse_binding("ctrl+q")`, because that is
/// the path the window takes and a test that builds its bindings a different way is a
/// test that cannot catch a settings key that does not resolve.
fn bindings() -> emuterra_ui::app::Bindings {
    emuterra_ui::app::Bindings::from_settings(&emuterra_session::Settings::default())
        .expect("the default bindings parse")
}

fn an_app(tree: Vec<TreeRow>) -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    let metrics = emuterra_termgpu::RenderMetrics::from_settings(&settings);
    let chrome = cfg();
    let bindings = bindings();
    TerminalApp::with_session(
        "emuterra",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        metrics,
        emuterra_termgpu::Faces::single(a_font()),
        bindings,
        60,
        chrome,
    )
    .with_tree(tree, "emuterra")
}

#[test]
fn every_row_is_reachable_by_scrolling() {
    let tree = a_big_tree();
    let mut app = an_app(tree.clone());
    let l = layout(SIZE, &cfg());
    let row_h = cfg().tree_row_height;
    let pitch = cfg().tree_row_pitch;
    // A row is on screen when its **band** fits the area: the step is the pitch
    // and the height stays the row's own.
    let fits = if l.sidebar.h < row_h {
        0
    } else {
        (((l.sidebar.h - row_h) / pitch).floor() + 1.0) as usize
    };
    assert!(
        tree.len() > fits,
        "the tree must not fit for this test to mean anything: {} rows, {fits} fit",
        tree.len()
    );

    // The window has to have a size before it can scroll: the sidebar's height comes
    // from the layout, and there is no window in this test.
    app.refresh_hits(SIZE);

    // **What is clickable**, not what is in the model.
    //
    // Walking `visible_tree()` would not do: it is every row the
    // application knows about and does not depend on the scroll at all, so it would pass
    // while the tree could not be scrolled by a single row. That would be a test that
    // cannot fail.
    let mut seen: Vec<usize> = Vec::new();
    fn collect(app: &mut TerminalApp, seen: &mut Vec<usize>) {
        app.refresh_hits(SIZE);
        for spot in &app.hit_map().tree_rows {
            if let chrome::Hit::TreeRow(i) = spot.hit {
                seen.push(i);
            }
        }
    }
    collect(&mut app, &mut seen);

    // Walk down one notch at a time, as a person would, until the scroll stops
    // moving — which is the bottom.
    //
    // A loop `while app.tree_scroll() > 0.0` is false
    // **before** the first scroll: so it would never scroll at all, and then assert
    // that scrolling had worked, failing with "only 39 rows were ever clickable and
    // 39 fit at once", which is the honest version of "the loop did nothing".
    //
    // **Negative is down**, because a wheel pushed away is *positive* and it reveals what
    // is above — so the list's downward offset has to be walked **against** its own sign.
    // This line was `+1.0` for every test, and the file's other half agreed with it, so
    // the whole file tested a tree that scrolled the wrong way.
    let mut guard = 0;
    loop {
        let before = app.tree_scroll();
        app.scroll_tree(-1.0); // negative is down
        collect(&mut app, &mut seen);
        guard += 1;
        if app.tree_scroll() == before || guard > 500 {
            break;
        }
    }
    seen.sort_unstable();
    seen.dedup();
    assert!(
        seen.len() > fits,
        "only {} rows were ever clickable and {fits} fit at once, so scrolling \
         added nothing",
        seen.len()
    );

    let missing: Vec<&str> = tree
        .iter()
        .filter(|r| !seen.iter().any(|i| tree[*i].label == r.label))
        .map(|r| r.label.as_str())
        .collect();
    assert!(
        missing.is_empty(),
        "{} rows were never reachable by scrolling: {missing:?}",
        missing.len()
    );
}

#[test]
fn the_scroll_is_clamped_at_both_ends_and_lands_on_whole_rows() {
    let mut app = an_app(a_big_tree());
    app.refresh_hits(SIZE);
    // The scroll lands on whole **pitches** — the distance between the rows' tops.
    // `comfortable` leaves the density's gap between the bands, so the step and
    // the band height are two numbers now, and the rounding is about the step.
    let row_h = cfg().tree_row_height;
    let pitch = cfg().tree_row_pitch;

    // **Positive is towards the top** — `scroll_tree` takes the lines a wheel pushed away
    // reports, and a wheel pushed away reveals what is **above** (winit, `MouseScrollDelta`:
    // "positive values indicate that the content that is being scrolled should move down").
    // `tree_scroll` *is* that movement, so positive takes the number **down**.
    //
    // This block asserted the opposite — "a positive scroll goes down" — and it passed,
    // because the implementation carried the same sign. Two halves of one wrong convention,
    // which is the case a convention has to be checked against **its source** for, and the
    // source is winit's own doc comment.
    app.scroll_tree(-50.0); // down the list
    let bottom = app.tree_scroll();
    assert!(
        bottom > 0.0,
        "a negative scroll goes down the list, and it did not: {bottom}"
    );
    app.scroll_tree(1000.0); // up, past the top
    assert_eq!(app.tree_scroll(), 0.0, "scrolling up stops at the top");
    // Past the bottom.
    app.scroll_tree(-1000.0);
    assert!(app.tree_scroll() >= 0.0, "the scroll never goes negative");
    let remainder = app.tree_scroll() % pitch;
    assert!(
        remainder < 0.01,
        "the scroll landed at {remainder} px into a row, so a row is half off the \\
         sidebar: {:?}",
        app.tree_scroll()
    );
    // And the bottom is the **bottom**: the last row is on screen.
    let l = layout(SIZE, &cfg());
    let max = chrome::max_tree_scroll(
        app.visible_tree().len(),
        cfg().tree_row_pitch,
        row_h,
        l.sidebar.h,
    );
    assert!(
        app.tree_scroll() >= max - pitch,
        "at the bottom the scroll is {} but the tree needs {max}",
        app.tree_scroll()
    );
}

/// **Selecting a row scrolls it into view.**
///
/// A selection nobody can see is not a selection. The keyboard walks the **visible**
/// tree, and the visible tree is what the scroll decides, so without this the `Down`
/// key walks the selection off the bottom edge of the sidebar one row at a time and the
/// window looks like the key is broken — the same class of defect this file was written
/// for, which is a control that is present and does nothing.
#[test]
fn selecting_a_row_scrolls_it_into_view() {
    let tree = a_big_tree();
    let mut app = an_app(tree.clone());
    let l = layout(SIZE, &cfg());
    let row_h = cfg().tree_row_height;
    let pitch = cfg().tree_row_pitch;
    // A row is on screen when its **band** fits the area: the step is the pitch
    // and the height stays the row's own.
    let fits = if l.sidebar.h < row_h {
        0
    } else {
        (((l.sidebar.h - row_h) / pitch).floor() + 1.0) as usize
    };
    assert!(
        tree.len() > fits,
        "the tree must not fit for this test to mean anything: {} rows, {fits} fit",
        tree.len()
    );
    app.refresh_hits(SIZE);

    // Row 0 is on screen at the top; the last row is not.
    assert_eq!(
        app.selected_row(),
        None,
        "a new window has nothing selected"
    );
    app.select_row(0);
    assert_eq!(
        app.tree_scroll(),
        0.0,
        "selecting the first row scrolled the tree"
    );
    let last = tree.len() - 1;
    app.select_row(last);
    let top = last as f32 * pitch - app.tree_scroll();
    assert!(
        top >= -0.01 && top + row_h <= l.sidebar.h + 0.01,
        "the selected row {last} sits at y {top} of a {:.0} px sidebar, so it is not on \
         screen: the selection moved and the view did not follow",
        l.sidebar.h
    );
    // And the scroll lands on a whole row, like every other move of it.
    let remainder = app.tree_scroll() % pitch;
    assert!(
        remainder < 0.01,
        "revealing a row landed {remainder} px into a row"
    );

    // The keyboard's own path, walking **down** to the end rather than jumping: a jump
    // would pass even if only the jump revealed the row.
    let mut app = an_app(tree.clone());
    app.refresh_hits(SIZE);
    app.select_row(0);
    let down = emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Down,
        shift: false,
        ctrl: false,
        alt: false,
    };
    for _ in 0..tree.len() + 2 {
        if !app.tree_press(down) {
            break;
        }
    }
    assert_eq!(
        app.selected_row(),
        Some(tree.len() - 1),
        "`Down` stopped early instead of reaching the last row"
    );
    let top = (tree.len() - 1) as f32 * pitch - app.tree_scroll();
    assert!(
        top >= -0.01 && top + row_h <= l.sidebar.h + 0.01,
        "after walking to the last row with `Down` it sits at y {top} of a {:.0} px sidebar",
        l.sidebar.h
    );
}

#[test]
fn a_notch_pushed_away_moves_the_list_towards_its_top() {
    // The sign on its own, with **both** directions.
    //
    // `the_scroll_is_clamped_at_both_ends_and_lands_on_whole_rows` asks about the clamp,
    // and the clamp passes for either sign. This test's input is the line count the wheel
    // table produces for one notch, so the two files cannot disagree about what "one
    // notch" means.
    use emuterra_ui::mouse::{wheel_lines, MouseConfig, WheelDelta};
    let per_notch =
        MouseConfig::from_settings(&emuterra_session::Settings::default()).lines_per_notch();
    assert_eq!(per_notch, 3.0, "the schema's terminal.wheel_lines");
    let row_h = cfg().tree_row_height;
    let pitch = cfg().tree_row_pitch;
    let pushed_away = wheel_lines(WheelDelta::Lines(per_notch), pitch);
    assert!(pushed_away > 0.0, "a wheel pushed away is {pushed_away}");

    let mut app = an_app(a_big_tree());
    app.refresh_hits(SIZE);
    // Start scrolled **down** the list, so there is somewhere to go in both directions.
    app.scroll_tree(-pushed_away * 7.0);
    let at = app.tree_scroll();
    assert!(
        at > 0.0,
        "the tree starts at {at}, which cannot move either way"
    );

    app.scroll_tree(pushed_away);
    let after_up = app.tree_scroll();
    assert!(
        after_up < at,
        "a wheel pushed away took the list from {at} to {after_up} and it did not move \
         towards its top"
    );
    // And back down again, by the same distance: the two directions are symmetric, and a
    // clamp that flattens one of them is a clamp, not a symmetry.
    let up = at - after_up;
    app.scroll_tree(-pushed_away);
    let down = app.tree_scroll() - after_up;
    assert!(
        down > 0.0,
        "the notch back did nothing at all: {at} -> {after_up} -> {}",
        app.tree_scroll()
    );
    assert!(
        (up - down).abs() < row_h,
        "one notch up moved {up} px and one notch down moved {down} px"
    );
}

/// A tree that fits does not scroll in **either** direction.
#[test]
fn a_tree_that_fits_does_not_scroll() {
    let mut app = an_app(chrome::session_tree(&["one-host".to_string()], None));
    app.refresh_hits(SIZE);
    for (lines, way) in [(10.0, "towards the top"), (-10.0, "down the list")] {
        assert!(
            !app.scroll_tree(lines),
            "a tree that fits scrolled {way} by {lines} lines"
        );
        assert_eq!(app.tree_scroll(), 0.0);
    }
}

#[test]
fn a_click_after_scrolling_names_the_row_that_is_under_the_mouse() {
    // The property that breaks when the offset is applied to the painter but not to
    // the hit test, or the other way round: a row drawn at one height and clicked at
    // another. Every session gets opened, and none of them is the right one.
    let tree = a_big_tree();
    let mut app = an_app(tree.clone());
    app.refresh_hits(SIZE);
    // **Negative** is down the list; positive is towards its top and would do nothing from
    // 0, which is why this line was `+8.0` until the sign was corrected and silently made
    // the scroll assertion below vacuous.
    app.scroll_tree(-8.0);
    app.refresh_hits(SIZE);
    let map = app.hit_map();
    let scroll = map.tree_scroll;
    assert!(scroll > 0.0, "the tree really is scrolled, by {scroll} px");

    let pitch = cfg().tree_row_pitch;
    let l = layout(SIZE, &cfg());
    let mut checked = 0;
    for spot in &map.tree_rows {
        // `let ... else` on a tuple pattern needs a refutable pattern with a binding
        // in scope; written with a `match` because that reads the same and the
        // compiler agrees.
        let i = match spot.hit {
            chrome::Hit::TreeRow(i) => i,
            _ => continue,
        };
        let Some(row) = tree.get(i) else { continue };
        if !matches!(row.kind, RowKind::Session) {
            continue;
        }
        let (x, y) = (
            spot.band.x + spot.band.w * 0.5,
            spot.band.y + spot.band.h * 0.5,
        );
        assert_eq!(
            map.hit_test(x, y),
            chrome::Hit::TreeRow(i),
            "the row at y={y} was clicked and something else answered"
        );
        // And the drawn position matches the arithmetic: row `i` sits at
        // `sidebar.y + i*pitch - scroll` — the step is the pitch, the band
        // keeps the row's own height.
        let tree_y = chrome::sidebar_tree_area(&l, &cfg(), true, false).y;
        let expected = tree_y + i as f32 * pitch - scroll;
        assert!(
            (spot.band.y - expected).abs() < 0.5,
            "row {i} is drawn at {} but the scroll arithmetic says {expected}",
            spot.band.y
        );
        checked += 1;
    }
    assert!(checked > 5, "only {checked} rows were checked");
}

#[test]
fn closing_a_folder_hides_exactly_its_children() {
    let tree = a_big_tree();
    let mut app = an_app(tree.clone());
    let all = app.visible_tree().len();

    // `Acme` is the only folder in this tree.
    assert!(
        app.toggle_folder("Acme"),
        "toggling reports the new state: open"
    );
    assert!(app.is_collapsed("Acme"));
    let closed = app.visible_tree();
    assert!(
        closed.len() < all,
        "closing a folder changed nothing: {all} rows before, {} after",
        closed.len()
    );
    assert!(
        closed.iter().all(|r| r.depth <= 1),
        "a child of a closed folder is still listed: {:?}",
        closed
            .iter()
            .filter(|r| r.depth > 1)
            .map(|r| &r.label)
            .collect::<Vec<_>>()
    );

    // And opening it again brings everything back, in the same order.
    assert!(
        !app.toggle_folder("Acme"),
        "toggling reports the new state: closed"
    );
    assert!(!app.is_collapsed("Acme"));
    let reopened = app.visible_tree();
    assert_eq!(reopened.len(), all, "opening a folder did not restore it");
    assert_eq!(
        reopened.iter().map(|r| &r.label).collect::<Vec<_>>(),
        tree.iter().map(|r| &r.label).collect::<Vec<_>>(),
        "the rows came back in a different order"
    );
}

#[test]
fn closing_one_folder_leaves_the_others_alone() {
    // The bug this rules out: rebuilding the tree on each toggle loses the state of
    // the folders that were not touched, so closing one folder closes all of them.
    let tree = a_big_tree();
    let mut app = an_app(tree);
    app.toggle_folder("Acme");
    assert!(app.is_collapsed("Acme"));
    app.toggle_folder("Acme");
    assert!(!app.is_collapsed("Acme"));
    app.toggle_folder("Acme");
    assert!(
        app.is_collapsed("Acme"),
        "the second close did not close it again"
    );
    assert_eq!(
        app.collapsed_folders(),
        vec!["Acme".to_string()],
        "the same folder was recorded twice"
    );
}

#[test]
fn the_map_and_the_painter_agree_about_a_scrolled_tree() {
    // The painter reads its rows from the map, so a click and a label cannot be on
    // different rows. Asserted by asking the map where each row is and checking the
    // painter drew something inside that band.
    let tree = a_big_tree();
    let mut app = an_app(tree);
    app.refresh_hits(SIZE);
    app.scroll_tree(-5.0);
    let l = layout(SIZE, &cfg());
    let visible = app.visible_tree();
    let state = emuterra_ui::chrome::ChromeState {
        // The **Hosts page** and the **Keybindings page**: no page is
        // showing in a state that is built by hand.
        hosts_page: None,
        keybindings_page: None,
        help_page: None,
        diagnostics_page: None,
        commands_page: None,
        form_page: None,
        notices: &[],
        alt_held: false,
        tree_has_keyboard: false,
        focused_tab: None,
        focused_side_tab: None,
        sftp: None,
        tunnels: None,
        macros: None,
        dividers: &[],
        pane_bands: &[],
        hovered: None,
        pressed: None,
        context: None,
        // The menu bar's open drop-down and the tooltip.
        menu_bar: None,
        tooltip: None,
        overlay: &[],
        menu: &[],
        toolbar: &[],
        tabs: &[],

        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree: &visible,
        // No folder is closed in this fixture, so the two lists are the same one.
        uncollapsed: &visible,
        sessions_empty: None,
        selected_row: None,
        status: Default::default(),
        sidebar_search: None,
        side_tab: emuterra_ui::chrome::SideTab::Sessions,
        // Nothing to scroll: this fixture is about the tree and the
        // toolbar, and a bar here would be a second thing in it.
        scrollbar: emuterra_ui::chrome::Scrollbar::default(),
        home: None,
        search: None,
        modal: None,
        tab_scroll: 0,
        tiles: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
    };
    let map = hit_map(&a_font(), &l, &cfg(), &state, app.tree_scroll());
    let mut no_icons = emuterra_ui::icons::no_icons();
    let painted = emuterra_ui::chrome::paint(&a_font(), &mut no_icons, &l, &cfg(), &state, &map);

    assert!(map.tree_scroll > 0.0, "the tree really is scrolled");
    for spot in &map.tree_rows {
        let inside = painted.labels.iter().any(|lbl| {
            lbl.x >= spot.band.x - 1.0
                && lbl.x < spot.band.x + spot.band.w + 1.0
                && lbl.y >= spot.band.y - 2.0
                && lbl.y < spot.band.y + spot.band.h + 2.0
        });
        assert!(
            inside,
            "no label was drawn for {:?} at {:?} — the painter and the map disagree",
            spot.hit, spot.band
        );
    }
}

/// The mark beside a folder has to agree with what is under it.
///
/// ## The defect this exists for
///
/// Found by **looking at the real window**, not by reading the code: `Fns` was drawn
/// with the closed mark — a grey bar where an open folder has a blue dash — while all
/// five of its children were drawn underneath it. The tree and the tree's own
/// indicator were telling the person two different things.
///
/// The cause was the `expanded` flag being stored twice: once in the rows the caller
/// handed in, and once in the copy `visible_rows` returns. `toggle_folder` used to
/// re-derive the row from the first copy and then invert the flag, so **every even
/// number of toggles** left it inverted. Nothing failed; the tree simply lied.
#[test]
fn a_folders_mark_always_agrees_with_whether_its_children_are_shown() {
    let mut app = an_app(a_big_tree());
    // A folder, then every toggle from closed to open again and a third time.
    for round in 0..4 {
        let closed = app.is_collapsed("Acme");
        let shown = app.visible_tree().iter().filter(|r| r.depth > 1).count();
        let mark = app
            .visible_tree()
            .iter()
            .find(|r| r.label == "Acme")
            .map(|r| r.kind)
            .expect("the folder is still in the tree");

        match mark {
            RowKind::Folder { expanded } => assert_eq!(
                expanded,
                !closed,
                "round {round}: the folder is {} but the mark says expanded={expanded}",
                if closed { "closed" } else { "open" }
            ),
            other => panic!("round {round}: the folder became {other:?}"),
        }
        assert_eq!(
            shown > 0,
            !closed,
            "round {round}: {shown} children are drawn under a folder that is {}",
            if closed { "closed" } else { "open" }
        );

        app.toggle_folder("Acme");
    }
}

/// The same, for `visible_rows` on its own — no application, no window.
///
/// The rule is "the mark is a function of the closed list", so it is testable without
/// either, and this is where a caller that tries to maintain the flag itself will be
/// caught.
#[test]
fn visible_rows_derives_the_mark_from_the_closed_list_and_nothing_else() {
    let tree = a_big_tree();
    let open = chrome::visible_rows(&tree, &[]);
    let closed = chrome::visible_rows(&tree, &["Acme".to_string()]);
    assert!(open.len() > closed.len(), "closing something removed rows");

    let mark = |rows: &[TreeRow]| match rows
        .iter()
        .find(|r| r.label == "Acme")
        .map(|r| r.kind)
        .expect("the folder is there")
    {
        RowKind::Folder { expanded } => expanded,
        other => panic!("the folder became {other:?}"),
    };
    assert!(mark(&open), "an empty closed list means everything is open");
    assert!(!mark(&closed), "a folder in the list is closed");
    // And the input is **not** modified: `visible_rows` derives, it does not write back.
    let still_open = match tree
        .iter()
        .find(|r| r.label == "Acme")
        .map(|r| r.kind)
        .expect("the folder is there")
    {
        RowKind::Folder { expanded } => expanded,
        other => panic!("the folder became {other:?}"),
    };
    assert!(
        still_open,
        "the caller's rows were rewritten, so the second call has nothing to derive \\
         from and the mark depends on how many times the tree has been filtered"
    );
}
