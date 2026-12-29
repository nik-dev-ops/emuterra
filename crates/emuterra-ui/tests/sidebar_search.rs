//! The sidebar's **one search box**.
//!
//! It narrows the list as you type — by name **or** by address, as a flat list of
//! hosts with no folder rows — and when the text is a target nobody saved, its
//! first row is *Connect to …*. The quick-connect field it replaced is gone.

use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::{Focus, TerminalApp};
use emuterra_ui::chrome::{self, layout, ChromeConfig};

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn cfg() -> ChromeConfig {
    ChromeConfig::from_settings(&emuterra_session::Settings::default())
}

const SIZE: (u32, u32) = (1400, 900);

fn key(code: KeyCode) -> Key {
    Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// Hosts with addresses and folders: `web-1` and `db-1` in `PROD`, `st-web` in `STAGE`.
fn an_app() -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    let mut rows = vec![chrome::TreeRow {
        depth: 0,
        label: "PROD".into(),
        kind: chrome::RowKind::Folder { expanded: true },
        connected: false,
        icon: None,
        badges: Vec::new(),
        tags: Vec::new(),
    }];
    let mut facts = Vec::new();
    for (alias, host, group) in [
        ("web-1", "192.0.2.1", "PROD"),
        ("db-1", "192.0.2.2", "PROD"),
        ("st-web", "198.51.100.5", "STAGE"),
    ] {
        if group == "STAGE" && rows.len() == 3 {
            rows.push(chrome::TreeRow {
                depth: 0,
                label: "STAGE".into(),
                kind: chrome::RowKind::Folder { expanded: true },
                connected: false,
                icon: None,
                badges: Vec::new(),
                tags: Vec::new(),
            });
        }
        rows.push(chrome::TreeRow {
            depth: 1,
            label: alias.into(),
            kind: chrome::RowKind::Session,
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        });
        facts.push(emuterra_session::filter::HostFacts {
            alias: alias.into(),
            user: "root".into(),
            group: group.into(),
            port: "22".into(),
            hostname: host.into(),
            tags: Vec::new(),
        });
    }
    TerminalApp::with_session(
        "emuterra",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        60,
        cfg(),
    )
    .with_tree(rows, "emuterra")
    .with_host_facts(facts)
}

fn type_text(app: &mut TerminalApp, text: &str) {
    for c in text.chars() {
        assert!(
            app.filter_press(key(KeyCode::Char(c))),
            "the key {c:?} was not the box's"
        );
    }
}

fn labels(app: &TerminalApp) -> Vec<String> {
    app.tree().iter().map(|r| r.label.clone()).collect()
}

fn box_point(app: &TerminalApp) -> (f32, f32) {
    let map = app.hit_map();
    let spot = map.sidebar_filter.as_ref().expect("the box is on screen");
    (
        spot.band.x + spot.band.w * 0.5,
        spot.band.y + spot.band.h * 0.5,
    )
}

#[test]
fn there_is_one_box_and_a_click_gives_it_the_keyboard() {
    let mut app = an_app();
    app.refresh_hits(SIZE);
    let (x, y) = box_point(&app);
    assert_eq!(app.click_at(x, y), chrome::Hit::SidebarFilter);
    assert_eq!(app.focus(), Focus::Filter);
}

#[test]
fn the_box_is_in_the_header_band_and_the_tree_starts_under_it() {
    let l = layout(SIZE, &cfg());
    let row = chrome::sidebar_filter_row(&l, &cfg());
    assert!(row.y >= l.quick_connect.y && row.y + row.h <= l.quick_connect.y + l.quick_connect.h);
    assert!((l.sidebar.y - (l.quick_connect.y + l.quick_connect.h)).abs() < 0.01);
}

#[test]
fn a_name_narrows_the_list_to_a_flat_list_of_hosts() {
    let mut app = an_app();
    assert_eq!(
        labels(&app),
        vec!["PROD", "web-1", "db-1", "STAGE", "st-web"]
    );
    app.focus_search_box();
    type_text(&mut app, "web");
    assert_eq!(
        labels(&app),
        vec!["web-1", "st-web"],
        "no folder row, no db-1"
    );
    assert!(app.tree().iter().all(|r| r.depth == 0));
    app.filter_press(key(KeyCode::Escape));
    assert_eq!(labels(&app).len(), 5, "Escape gives the tree back");
}

#[test]
fn an_address_finds_the_host_by_where_it_is() {
    let mut app = an_app();
    app.focus_search_box();
    type_text(&mut app, "192.0.2.1");
    assert_eq!(labels(&app), vec!["web-1"]);
}

#[test]
fn a_folder_name_matches_no_host_unless_group_is_used() {
    let mut app = an_app();
    app.focus_search_box();
    type_text(&mut app, "PROD");
    assert!(
        app.tree().is_empty() || labels(&app) == vec!["PROD"],
        "{:?}",
        labels(&app)
    );
    app.filter_press(key(KeyCode::Escape));
    app.focus_search_box();
    type_text(&mut app, "group:PROD");
    assert_eq!(labels(&app), vec!["web-1", "db-1"]);
}

#[test]
fn enter_connects_to_the_best_match() {
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let log = std::sync::Arc::clone(&seen);
    let mut app = an_app().on_open_session(move |target, _bridge| {
        log.lock().unwrap().push(target.name.clone());
        emuterra_ui::session::Session::spawn_local(80, 24).map_err(|e| e.to_string())
    });
    app.focus_search_box();
    type_text(&mut app, "db-");
    app.filter_press(key(KeyCode::Enter));
    wait_for(&mut app, &seen, 1);
    assert_eq!(*seen.lock().unwrap(), vec!["db-1".to_string()]);
    assert_eq!(app.filter_field().value(), "", "the box is emptied");
    assert_eq!(app.focus(), Focus::Terminal);
    assert_eq!(labels(&app).len(), 5, "and the tree is whole again");
}

fn wait_for(app: &mut TerminalApp, seen: &std::sync::Arc<std::sync::Mutex<Vec<String>>>, n: usize) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < deadline && seen.lock().unwrap().len() < n {
        app.collect_opened();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn a_target_nobody_saved_is_the_first_row_and_enter_connects_to_it() {
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let log = std::sync::Arc::clone(&seen);
    let mut app = an_app().on_open_session(move |target, _bridge| {
        log.lock().unwrap().push(target.name.clone());
        emuterra_ui::session::Session::spawn_local(80, 24).map_err(|e| e.to_string())
    });
    app.focus_search_box();
    type_text(&mut app, "deploy@198.51.100.9");
    assert_eq!(labels(&app), vec!["deploy@198.51.100.9"]);
    assert!(app.is_connect_offer(0));
    app.filter_press(key(KeyCode::Enter));
    wait_for(&mut app, &seen, 1);
    assert_eq!(
        *seen.lock().unwrap(),
        vec!["deploy@198.51.100.9".to_string()]
    );
}

#[test]
fn a_saved_address_is_a_host_row_and_not_an_offer() {
    let mut app = an_app();
    app.focus_search_box();
    type_text(&mut app, "192.0.2.1");
    assert!(!app.is_connect_offer(0));
}

#[test]
fn one_click_on_the_connect_row_connects() {
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let log = std::sync::Arc::clone(&seen);
    let mut app = an_app().on_open_session(move |target, _bridge| {
        log.lock().unwrap().push(target.name.clone());
        emuterra_ui::session::Session::spawn_local(80, 24).map_err(|e| e.to_string())
    });
    app.focus_search_box();
    type_text(&mut app, "root@198.51.100.77:2200");
    app.refresh_hits(SIZE);
    let (x, y) = {
        let map = app.hit_map();
        let spot = map
            .tree_rows
            .iter()
            .find(|s| s.hit == chrome::Hit::TreeRow(0))
            .expect("the first row is on screen");
        (spot.band.x + 40.0, spot.band.y + spot.band.h * 0.5)
    };
    app.click_at(x, y);
    wait_for(&mut app, &seen, 1);
    assert_eq!(seen.lock().unwrap().len(), 1, "one click was enough");
}

#[test]
fn what_is_typed_does_not_also_go_to_the_shell() {
    let mut app = an_app();
    app.focus_search_box();
    for c in "typing".chars() {
        assert!(app.filter_press(key(KeyCode::Char(c))));
    }
    assert!(!app.filter_press(key(KeyCode::Char('x'))) || app.focus() == Focus::Filter);
}

#[test]
fn clicking_the_terminal_takes_the_keyboard_but_keeps_the_search() {
    let mut app = an_app();
    app.refresh_hits(SIZE);
    app.focus_search_box();
    type_text(&mut app, "web");
    app.click_at(1200.0, 500.0);
    assert_eq!(app.focus(), Focus::Terminal);
    assert_eq!(app.filter_field().value(), "web", "the text is kept");
    assert_eq!(labels(&app), vec!["web-1", "st-web"], "and so is the list");
}

#[test]
fn the_show_hosts_action_opens_the_sidebar_and_keeps_the_query() {
    let mut app = an_app();
    app.refresh_hits(SIZE);
    app.focus_search_box();
    type_text(&mut app, "web");
    app.toggle_sidebar();
    assert!(app.sidebar_is_collapsed());
    app.show_hosts();
    assert!(!app.sidebar_is_collapsed());
    assert_eq!(app.focus(), Focus::Filter);
    assert_eq!(app.filter_field().value(), "web");
}

#[test]
fn a_row_shows_its_folder_muted_and_the_connect_row_says_so() {
    let mut app = an_app();
    app.refresh_hits(SIZE);
    let l = layout(SIZE, &cfg());
    app.focus_search_box();
    type_text(&mut app, "web");
    app.refresh_hits(SIZE);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let painted = chrome::paint(
        &a_font(),
        &mut no_icons,
        &l,
        &cfg(),
        &state_of(&app),
        &app.hit_map(),
    );
    let folder = painted
        .labels
        .iter()
        .find(|x| x.text == "PROD")
        .expect("the folder is a muted suffix of web-1");
    assert_eq!(folder.color, cfg().text_muted);
    assert!(
        !painted
            .labels
            .iter()
            .any(|x| x.text == "STAGE" && x.color != cfg().text_muted),
        "a folder is never a row"
    );

    app.filter_press(key(KeyCode::Escape));
    app.focus_search_box();
    type_text(&mut app, "root@203.0.113.9");
    app.refresh_hits(SIZE);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let painted = chrome::paint(
        &a_font(),
        &mut no_icons,
        &l,
        &cfg(),
        &state_of(&app),
        &app.hit_map(),
    );
    assert!(
        painted
            .labels
            .iter()
            .any(|x| x.text.contains("Connect to") && x.text.contains("root@203.0.113.9")),
        "the first row says what it does"
    );
}

fn state_of(app: &TerminalApp) -> emuterra_ui::chrome::ChromeState<'_> {
    emuterra_ui::chrome::ChromeState {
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
        tree: app.tree(),
        // The same rows before the collapse — what a folder's count is
        // counted over — and the selected row.
        uncollapsed: app.tree(),
        sessions_empty: None,
        selected_row: None,
        status: Default::default(),
        sidebar_search: Some(app.search_view()),
        side_tab: emuterra_ui::chrome::SideTab::Sessions,
        // No history and no unseen output, so the bar and the pill are not
        // drawn. This fixture is about something else, and a bar here would be
        // a second thing in it to read past.
        scrollbar: emuterra_ui::chrome::Scrollbar::default(),
        home: None,
        search: None,
        modal: None,
        tab_scroll: 0,
        tiles: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: emuterra_ui::app::sidebar_filter_view(
            app.filter_field(),
            true,
            app.focus() == Focus::Filter,
        ),
        transfer_line: None,
    }
}

/// The matched letters are what the person is checking, so they read at the
/// text level on the mark behind them: in every theme, on the selected row and
/// in the muted words after the name.
#[test]
fn a_matched_letter_reads_on_its_mark_in_every_theme() {
    for theme in emuterra_session::themes::names() {
        for scale in [1.0f32, 1.5, 2.0] {
            for (query, selected) in [
                ("192", None),
                ("192", Some(0)),
                ("web", None),
                ("web", Some(0)),
            ] {
                let mut settings = emuterra_session::Settings::default();
                settings.set("ui.theme", theme).expect("a shipped theme");
                let mut cfg = ChromeConfig::from_settings(&settings);
                cfg.scale = scale;
                let mut app = an_app();
                app.focus_search_box();
                type_text(&mut app, query);
                app.refresh_hits(SIZE);
                let l = layout(SIZE, &cfg);
                let mut state = state_of(&app);
                state.selected_row = selected;
                let painted = chrome::paint(
                    &a_font(),
                    &mut emuterra_ui::icons::no_icons(),
                    &l,
                    &cfg,
                    &state,
                    &app.hit_map(),
                );
                let marks: Vec<_> = painted
                    .rects
                    .iter()
                    .filter(|r| r.color == cfg.accent_muted && r.y >= l.sidebar.y)
                    .collect();
                assert!(!marks.is_empty(), "{theme}: {query} is marked");
                for mark in marks {
                    // The last label drawn over the mark is the one that is seen.
                    let over = painted
                        .labels
                        .iter()
                        .rfind(|t| (t.y - mark.y).abs() < 0.5 && t.x < mark.x + mark.w * 0.5)
                        .expect("a label over the mark");
                    let ratio = emuterra_ui::look::contrast_ratio(over.color, mark.color);
                    assert!(
                        ratio >= 4.5,
                        "{theme} at {scale}, selected {selected:?}: {:?} is {ratio:.2}:1",
                        over.text
                    );
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// The save offer after a connect from the box
// ---------------------------------------------------------------------------

type Targets = std::sync::Arc<std::sync::Mutex<Vec<emuterra_ui::connect::ConnectTarget>>>;

/// An app whose connects succeed, and the targets they were asked for.
fn a_connecting_app() -> (TerminalApp, Targets) {
    let seen: Targets = Default::default();
    let log = std::sync::Arc::clone(&seen);
    let app = an_app().on_open_session(move |target, _bridge| {
        log.lock().unwrap().push(target.clone());
        Ok(emuterra_ui::session::Session::placeholder(80, 24))
    });
    (app, seen)
}

/// Collects until the window has `panes` panes.
fn collect_until(app: &mut TerminalApp, panes: usize) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while app.pane_count() < panes {
        assert!(std::time::Instant::now() < deadline, "no session arrived");
        app.collect_opened();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn search_connect(app: &mut TerminalApp, text: &str) {
    let panes = app.pane_count() + 1;
    app.focus_search_box();
    type_text(app, text);
    app.filter_press(key(KeyCode::Enter));
    collect_until(app, panes);
}

fn offers_to_save(app: &TerminalApp) -> bool {
    app.modal_buttons()
        .iter()
        .any(|(_, _, key)| key == emuterra_ui::typed_ssh_offer::SAVE_OFFER)
}

fn answer_not_now(app: &mut TerminalApp) {
    let ordinal = app
        .modal_buttons()
        .into_iter()
        .find(|(_, _, key)| key == emuterra_ui::typed_ssh_offer::NOT_NOW)
        .expect("the offer has its Not now")
        .0;
    app.modal_button_press(ordinal);
}

#[test]
fn a_connect_to_an_unsaved_target_offers_to_save_it_once() {
    let (mut app, _seen) = a_connecting_app();
    search_connect(&mut app, "deploy@198.51.100.9");
    assert!(offers_to_save(&app), "no offer after the connect");
    answer_not_now(&mut app);
    search_connect(&mut app, "deploy@198.51.100.9");
    assert!(!offers_to_save(&app), "asked a second time");
}

#[test]
fn an_ssh_command_in_the_box_connects_as_it_would_in_a_shell() {
    let (mut app, seen) = a_connecting_app();
    search_connect(&mut app, "ssh deploy@198.51.100.9 -p 2222 -J 192.0.2.9");
    let target = seen.lock().unwrap()[0].clone();
    assert_eq!(target.name, "deploy@198.51.100.9:2222");
    assert_eq!(
        target.command_line,
        vec![("ProxyJump".to_string(), "192.0.2.9".to_string())]
    );
    assert!(offers_to_save(&app));
}

#[test]
fn a_saved_host_is_not_offered() {
    let (mut app, _seen) = a_connecting_app();
    search_connect(&mut app, "db-1");
    assert!(!offers_to_save(&app));
    search_connect(&mut app, "ssh db-1");
    assert!(!offers_to_save(&app));
}

#[test]
fn the_offer_waits_for_another_panel_to_close() {
    let (mut app, _seen) = a_connecting_app();
    app.focus_search_box();
    type_text(&mut app, "deploy@198.51.100.9");
    app.filter_press(key(KeyCode::Enter));
    assert!(app.open_connect_dialog());
    collect_until(&mut app, 2);
    assert!(app.connect_dialog_is_open(), "the offer took the panel");
    app.close_modal();
    app.collect_opened();
    assert!(offers_to_save(&app));
}

// ---------------------------------------------------------------------------
// The keyboard moves through the matches
// ---------------------------------------------------------------------------

fn press(app: &mut TerminalApp, code: KeyCode) {
    assert!(app.filter_press(key(code)));
}

#[test]
fn down_and_enter_open_the_second_match() {
    let (mut app, seen) = a_connecting_app();
    app.focus_search_box();
    type_text(&mut app, "web");
    assert_eq!(app.search_choice(), Some(0));
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Down);
    assert_eq!(app.search_choice(), Some(1), "the last match holds");
    press(&mut app, KeyCode::Up);
    press(&mut app, KeyCode::Down);
    assert_eq!(app.filter_field().value(), "web", "the field is untouched");
    press(&mut app, KeyCode::Enter);
    collect_until(&mut app, 2);
    assert_eq!(seen.lock().unwrap()[0].name, "st-web");
    assert_eq!(app.search_choice(), None, "the search is over");
}

#[test]
fn typing_starts_again_at_the_first_match() {
    let mut app = an_app();
    app.focus_search_box();
    type_text(&mut app, "we");
    press(&mut app, KeyCode::Down);
    type_text(&mut app, "b");
    assert_eq!(app.search_choice(), Some(0));
}

#[test]
fn the_chosen_match_is_scrolled_into_view_a_page_at_a_time() {
    let rows = (0..100)
        .map(|n| chrome::TreeRow {
            depth: 0,
            label: format!("node-{n:03}"),
            kind: chrome::RowKind::Session,
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        })
        .collect();
    let mut app = an_app().with_tree(rows, "emuterra");
    app.set_window_size(SIZE);
    app.focus_search_box();
    type_text(&mut app, "node");
    press(&mut app, KeyCode::PageDown);
    let page = app.search_choice().expect("a choice");
    assert!(page > 1, "a page is more than a row: {page}");
    for _ in 0..10 {
        press(&mut app, KeyCode::PageDown);
    }
    assert_eq!(app.search_choice(), Some(app.tree().len() - 1));
    assert!(app.tree_scroll() > 0.0, "the row is on screen");
    press(&mut app, KeyCode::PageUp);
    assert_eq!(app.search_choice(), Some(app.tree().len() - 1 - page));
}

#[test]
fn saving_after_the_connect_stores_the_host_and_dials_nothing() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let bookmarks = dir.path().join("bookmarks.toml");
    let (app, seen) = a_connecting_app();
    let mut app = app.with_host_source(emuterra_ui::host_details_dialog::HostSource {
        ssh_config: dir.path().join("config"),
        bookmarks: bookmarks.clone(),
        settings_path: Some(dir.path().join("settings.toml")),
        store: std::sync::Arc::new(emuterra_secrets::MemoryStore::new()),
        agent: None,
        reveal_s: 30,
        clipboard_clear_s: 60,
        clock: std::sync::Arc::new(emuterra_ui::host_details_dialog::TestClock::new()),
    });
    search_connect(&mut app, "deploy@198.51.100.9");
    let panes = app.pane_count();
    press_named(&mut app, emuterra_ui::typed_ssh_offer::SAVE_OFFER);
    let foot: Vec<String> = app.modal_buttons().into_iter().map(|b| b.2).collect();
    assert!(app.connect_dialog_is_open());
    assert!(
        !app.modal_lines().join("\n").contains("Connect"),
        "the form still offers to connect: {:?}",
        app.modal_lines()
    );
    assert!(foot
        .iter()
        .any(|key| key == emuterra_ui::connect_dialog::CONNECT));

    press_named(&mut app, emuterra_ui::connect_dialog::CONNECT);
    for _ in 0..5 {
        app.collect_opened();
    }
    assert_eq!(seen.lock().unwrap().len(), 1, "saving dialled again");
    assert_eq!(app.pane_count(), panes);
    let saved =
        emuterra_session::bookmarks::BookmarkStore::with_settings(bookmarks, dir.path().join("s"))
            .load()
            .expect("the bookmarks");
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].hostname, "198.51.100.9");
    assert!(
        app.tab_titles()
            .iter()
            .any(|tab| tab.title == saved[0].name),
        "the tab did not take the saved name: {:?}",
        app.tab_titles()
    );
}

fn press_named(app: &mut TerminalApp, wanted: &str) {
    let ordinal = app
        .modal_buttons()
        .into_iter()
        .find(|(_, _, key)| key == wanted)
        .unwrap_or_else(|| panic!("no `{wanted}` button"))
        .0;
    app.modal_button_press(ordinal);
}
