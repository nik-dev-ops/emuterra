//! The toolbar *Split* button's **menu**.
//!
//! Emuterra's button ran only the vertical split, which is one of the four and not
//! the question the button asks.
//!
//! The three rows that already existed call the **same** `Action`/`ChromeAction` the
//! keys and the other menus call; *Single* is the one new behaviour. This file holds
//! both halves down: the menu is a door, and each row's effect is its own.

use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::{ChromeConfig, Hit, TOOLBAR_ITEMS};
use emuterra_ui::context_menu::Rows;
use emuterra_ui::split::SplitAxis;

const WINDOW: (u32, u32) = (816, 639);

fn settings() -> emuterra_session::Settings {
    emuterra_session::Settings::default()
}

/// An application with **one** local shell in **one** tab, one frame drawn.
fn an_app() -> TerminalApp {
    let s = settings();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let mut app = TerminalApp::with_session(
        "hosts",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&s),
    );
    app.refresh_hits(WINDOW);
    app
}

/// Clicks the toolbar's *Split* and returns the button's band.
fn click_split(app: &mut TerminalApp) -> emuterra_ui::chrome::Band {
    let index = TOOLBAR_ITEMS
        .iter()
        .position(|label| *label == "toolbar.split")
        .expect("the toolbar has a Split button");
    let band = app
        .hit_map()
        .toolbar
        .iter()
        .find(|spot| spot.hit == Hit::ToolbarButton(index))
        .expect("the Split button has a band")
        .band;
    app.click_menu_or_toolbar(Hit::ToolbarButton(index));
    band
}

/// Opens the menu and clicks row `row`.
fn choose(app: &mut TerminalApp, row: usize) {
    click_split(app);
    assert_eq!(
        app.context.as_ref().map(|open| open.rows),
        Some(Rows::Split),
        "the Split button opens the split menu"
    );
    app.refresh_hits(WINDOW);
    let band = app
        .hit_map()
        .context_rows
        .iter()
        .find(|spot| spot.hit == Hit::ContextItem(row))
        .unwrap_or_else(|| panic!("row {row} is not in the menu"))
        .band;
    assert!(
        app.menu_click((band.x + band.w * 0.5, band.y + band.h * 0.5)),
        "the menu took the click"
    );
}

fn key(code: KeyCode) -> Key {
    Key {
        code,
        ctrl: false,
        shift: false,
        alt: false,
    }
}

/// **The button opens the four-row menu, under the button** — not a vertical split.
#[test]
fn the_split_button_opens_a_four_row_menu_under_itself() {
    let mut app = an_app();
    let band = click_split(&mut app);
    let open = app.context.as_ref().expect("the menu is open");
    assert_eq!(open.rows, Rows::Split);
    assert_eq!(
        open.rows
            .items()
            .iter()
            .map(|item| item.label_key)
            .collect::<Vec<_>>(),
        vec![
            "context.single-terminal-mode",
            "context.split-vertically",
            "context.split-horizontally",
            "context.split-into-four",
            "context.split-with-same-host",
            "context.split-with-local",
            "context.split-with-bookmark",
        ],
        "the four rows of the menu, in order, and the two choices of the new pane"
    );
    assert_eq!(
        open.at,
        (band.x, band.y + band.h),
        "the menu is anchored under the button that opened it"
    );
    assert_eq!(app.pane_count(), 1, "opening the menu did not cut anything");

    // Every row is a target in the frame's map, so every row can be clicked.
    let map = app.refresh_hits(WINDOW);
    for row in 0..4 {
        assert!(
            map.context_rows
                .iter()
                .any(|spot| spot.hit == Hit::ContextItem(row)),
            "row {row} is drawn but is not in the hit map"
        );
    }
}

/// **Each row does its own thing**: the two cuts, the quad, and *Single*.
#[test]
fn each_row_does_its_own_thing() {
    // *Split Vertically*: two panes, side by side.
    let mut vertical = an_app();
    choose(&mut vertical, 1);
    assert_eq!(vertical.pane_count(), 2, "the vertical row cut the pane");
    let bands = vertical.pane_bands(WINDOW);
    assert_eq!(bands[0].1.y, bands[1].1.y, "side by side share a top");
    assert!(bands[0].1.x < bands[1].1.x, "and are ordered left to right");

    // *Split Horizontally*: two panes, one above the other.
    let mut horizontal = an_app();
    choose(&mut horizontal, 2);
    assert_eq!(horizontal.pane_count(), 2);
    let bands = horizontal.pane_bands(WINDOW);
    assert_eq!(bands[0].1.x, bands[1].1.x, "stacked panes share a left");
    assert!(bands[0].1.y < bands[1].1.y, "and are ordered top to bottom");

    // *Split into four*: the 2×2 grid, through the **same** quad the View row and
    // `Action::Quad` use.
    let mut four = an_app();
    choose(&mut four, 3);
    assert_eq!(four.pane_count(), 4, "the quad row made four panes");
    let mut by_quad = an_app();
    assert!(by_quad.split_into_four(), "the quad action");
    assert_eq!(
        four.pane_bands(WINDOW).len(),
        by_quad.pane_bands(WINDOW).len(),
        "the menu's row and the quad action make the same layout"
    );

    // *Single*: back to one pane.
    choose(&mut four, 0);
    assert_eq!(four.pane_count(), 1, "single terminal mode left one pane");
}

/// **Single closes the other panes, not the tab**, and the focused session survives.
#[test]
fn single_closes_the_other_panes_and_the_focused_session_survives() {
    let mut app = an_app();
    assert!(app.split_into_four(), "four panes");
    assert_eq!(app.pane_count(), 4);
    let tab = app.active_tab();
    let tabs_before = app.tab_count();

    assert!(app.focus_pane(2), "the third pane has the focus");
    // The strip names the focused pane with a `+N` for the panes behind it; the
    // session's own title is the part before it.
    let title = app.tab_titles()[tab]
        .title
        .split(" +")
        .next()
        .expect("a title")
        .to_string();
    choose(&mut app, 0);

    assert_eq!(app.pane_count(), 1, "exactly one pane is left");
    assert_eq!(app.active_tab(), tab, "the tab is still the one showing");
    assert_eq!(
        app.tab_count(),
        tabs_before,
        "single terminal mode closed panes, not the tab"
    );
    assert_eq!(
        app.active_index(),
        Some(0),
        "the survivor is the only pane, and it has the keyboard"
    );
    assert_eq!(
        app.tab_titles()[tab].title,
        title,
        "the focused session is the one that survived"
    );
}

/// **The menu is reachable from the keyboard**, like every other menu.
#[test]
fn the_menu_is_keyboard_reachable_and_every_row_choosable() {
    let mut app = an_app();
    click_split(&mut app);
    assert!(app.menu_key(key(KeyCode::Down)), "the menu takes Down");
    assert_eq!(
        app.context.as_ref().and_then(|open| open.selected),
        Some(0),
        "the first Down lands on the first row"
    );
    assert!(app.menu_key(key(KeyCode::Down)));
    assert_eq!(
        app.context.as_ref().and_then(|open| open.selected),
        Some(1),
        "the second Down lands on Split Vertically"
    );
    assert!(app.menu_key(key(KeyCode::Enter)), "the menu takes Enter");
    assert_eq!(app.pane_count(), 2, "the keyboard chose the vertical split");
    assert!(app.context.is_none(), "and the menu closed");
}

/// **The button is a door, not a split**: the keyboard's vertical split is still
/// `terminal.split_vertical_key`, and the button itself cuts nothing.
#[test]
fn the_button_does_not_cut_and_the_key_still_does() {
    let mut app = an_app();
    click_split(&mut app);
    assert_eq!(app.pane_count(), 1, "opening the menu cut nothing");
    app.menu_key(key(KeyCode::Escape));
    assert!(app.context.is_none(), "Esc closes the menu");

    let chord = Key {
        code: KeyCode::Char('e'),
        ctrl: true,
        shift: true,
        alt: false,
    };
    let action = app
        .press(chord)
        .expect("the split chord is the window's own");
    assert!(matches!(
        action,
        emuterra_ui::app::Action::SplitPane(SplitAxis::Vertical)
    ));
    app.apply(action);
    assert_eq!(app.pane_count(), 2, "the chord still cuts vertically");
}

/// An application over a config with two aliases and a bookmark file.
fn an_app_with_hosts(dir: &tempfile::TempDir) -> TerminalApp {
    let config = dir.path().join("config");
    std::fs::write(
        &config,
        "Host box-1\n  HostName 192.0.2.201\n  User deploy\nHost box-2\n  HostName 192.0.2.202\n",
    )
    .expect("the config");
    an_app().with_host_source(emuterra_ui::host_details_dialog::HostSource {
        ssh_config: config,
        bookmarks: dir.path().join("bookmarks.toml"),
        settings_path: Some(dir.path().join("settings.toml")),
        store: std::sync::Arc::new(emuterra_secrets::MemoryStore::new()),
        agent: None,
        reveal_s: 30,
        clipboard_clear_s: 30,
        clock: std::sync::Arc::new(emuterra_ui::host_details_dialog::SystemClock::new()),
    })
}

/// The menu's *Bookmark…* row opens a picker of the ssh aliases and
/// bookmarks and splits **nothing** until a name is chosen.
#[test]
fn the_bookmark_row_opens_a_picker_and_cuts_nothing_yet() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app_with_hosts(&dir);
    let row = Rows::Split
        .items()
        .iter()
        .position(|i| i.label_key == "context.split-with-bookmark")
        .expect("the menu has the Bookmark row");
    choose(&mut app, row);
    assert!(app.modal_is_open(), "the picker is a centred pop-up");
    assert!(!app.form_page_is_shown(), "and not a tab in the strip");
    assert_eq!(
        app.split_bookmark_names(),
        ["box-1".to_string(), "box-2".to_string()],
        "the picker lists the ssh aliases"
    );
    assert_eq!(
        app.pane_count(),
        1,
        "nothing is split until a name is chosen"
    );
}

/// Choosing a name splits the pane and the **new** pane is opened
/// for that host; the first pane stays local and the tab keeps its title.
#[test]
fn choosing_a_bookmark_splits_to_that_host() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app_with_hosts(&dir);
    let title_before: Vec<String> = app.tab_titles().iter().map(|t| t.title.clone()).collect();
    assert!(app.open_split_bookmark_picker());
    assert!(app.split_bookmark_chosen(1), "the split was made");
    assert_eq!(app.pane_count(), 2);
    assert_eq!(
        app.pane_host_names(),
        vec![None, Some("box-2".to_string())],
        "the new pane is for the chosen host"
    );
    let title_after: Vec<String> = app.tab_titles().iter().map(|t| t.title.clone()).collect();
    // A tab of several panes says `+N` after its title; the title itself stays.
    assert!(
        title_after[1].starts_with(&title_before[1]),
        "the tab keeps its title: {title_before:?} -> {title_after:?}"
    );
}

/// A pane that was a placeholder and was
/// then **filled** with a real session must drop its retry button, or the next split —
/// which changes the pane's width — writes the placeholder's sentence again over
/// the live session and drops it (closing the remote shell).
#[test]
fn a_filled_placeholder_keeps_its_session_through_a_later_split() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app_with_hosts(&dir).on_open_session(|_target, _bridge| {
        emuterra_ui::session::Session::spawn_local(80, 24).map_err(|e| e.to_string())
    });
    assert!(app.open_split_bookmark_picker());
    assert!(app.split_bookmark_chosen(0), "the first split was made");
    // The connect runs on a worker thread: wait for the pane to be filled. The
    // placeholder carries a drawn `Connect` button; a live shell does not (the
    // sentence beside it wraps at the pane's width, the button's word does not).
    // The bound is generous because spawning a ConPTY shell took more than 5 s
    // while the full gate loaded the machine; the loop ends as soon as the pane
    // is filled, so a quiet machine still finishes in well under 1 s.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while app.pane_contains(1, "Connect") && std::time::Instant::now() < deadline {
        app.tick();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(
        !app.pane_contains(1, "Connect"),
        "the placeholder was filled with the session"
    );
    // A second cut changes that pane's grid: its session must survive the resize.
    // (A horizontal cut: the filled pane is now brought to its real tile size, which
    // in this narrow test window leaves it too few columns for a side-by-side cut.)
    let cut = app.split_pane(SplitAxis::Horizontal);
    assert!(cut, "{}", app.note());
    app.refresh_hits(WINDOW);
    assert!(
        !app.pane_contains(1, "Connect"),
        "the filled pane was not turned back into a placeholder by the resize"
    );
}

/// The **Split to a bookmark** picker has the
/// standard foot — *Split* disabled until a row is chosen, with the reason in
/// the footer's status, and *Cancel* last.
#[test]
fn the_split_bookmark_picker_has_a_foot_whose_primary_waits_for_a_row() {
    use emuterra_termcore::{Key, KeyCode};
    use emuterra_ui::modal::{ButtonRole, ModalRow};

    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app_with_hosts(&dir);
    assert!(app.open_split_bookmark_picker());
    let Some(ModalRow::Buttons { buttons, .. }) = app.modal_rows().last() else {
        panic!("the picker has no foot: {:?}", app.modal_rows());
    };
    let primary = buttons
        .iter()
        .find(|b| b.key == "split")
        .expect("the foot has a Split button");
    assert_eq!(primary.role, ButtonRole::Primary);
    assert!(
        !primary.enabled,
        "Split is pressable before a row is chosen"
    );
    assert!(
        buttons.iter().any(|b| b.key == "cancel"),
        "the way out is in the foot"
    );
    assert_eq!(
        app.modal_footer_status(),
        Some("Choose a bookmark first."),
        "a disabled button says why"
    );
    assert_eq!(
        app.pane_count(),
        1,
        "nothing is split until a name is chosen"
    );

    // A row is chosen: the foot follows in the same frame.
    assert!(app.modal_press(Key {
        code: KeyCode::Down,
        shift: false,
        ctrl: false,
        alt: false,
    }));
    let Some(ModalRow::Buttons { buttons, .. }) = app.modal_rows().last() else {
        panic!("the foot is gone");
    };
    assert!(
        buttons
            .iter()
            .find(|b| b.key == "split")
            .expect("Split")
            .enabled,
        "Split stayed disabled after a row was chosen"
    );
    // The foot's Split answers the chosen row.
    let ordinal = app
        .modal_buttons()
        .into_iter()
        .find(|(_, _, key)| key == "split")
        .map(|(n, _, _)| n)
        .expect("the Split button");
    assert_eq!(app.modal_button_press(ordinal).as_deref(), Some("split"));
    assert!(!app.modal_is_open(), "the picker stayed open after Split");
    assert_eq!(app.pane_count(), 2, "Split did not split");
    assert_eq!(
        app.pane_host_names(),
        vec![None, Some("box-2".to_string())],
        "the new pane is for the chosen host"
    );
}
