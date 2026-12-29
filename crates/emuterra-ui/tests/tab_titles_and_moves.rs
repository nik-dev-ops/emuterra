//! tabs, the Files tab's move and cancel, the form page's way back, and the
//! words of the choices.

use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::session::Session;

const WINDOW: (u32, u32) = (1100, 720);

fn an_app() -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    TerminalApp::with_session(
        "emuterra",
        Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    )
}

/// Names every session tab by what its shell says (`OSC 0`).
fn name_tabs(app: &mut TerminalApp, names: &[&str]) {
    for (i, name) in names.iter().enumerate() {
        app.select_tab(usize::from(app.home_tab()) + i);
        app.active_session_mut()
            .expect("a session")
            .terminal_mut()
            .advance(format!("\x1b]0;{name}\x07").as_bytes());
    }
}

fn session_titles(app: &TerminalApp) -> Vec<String> {
    app.tab_titles()
        .into_iter()
        .filter(|t| !t.home)
        .map(|t| t.title)
        .collect()
}

#[test]
fn a_shells_own_title_names_its_tab_and_the_rest_are_numbered() {
    let mut app = an_app();
    app.paint_frame(WINDOW);
    assert!(app.open_local_tab());
    assert!(app.open_local_tab());
    // Tab 0 says its title; the other two say nothing.
    for (i, text) in ["build log", "", ""].iter().enumerate() {
        app.select_tab(usize::from(app.home_tab()) + i);
        app.active_session_mut()
            .expect("a session")
            .terminal_mut()
            .advance(format!("\x1b]0;{text}\x07").as_bytes());
    }
    assert_eq!(session_titles(&app), ["build log", "Local", "Local 2"]);
}

#[test]
fn dragging_a_tab_along_the_strip_reorders_it() {
    let mut app = an_app();
    app.paint_frame(WINDOW);
    app.open_local_tab();
    app.open_local_tab();
    name_tabs(&mut app, &["A", "B", "C"]);
    let home = usize::from(app.home_tab());
    // C (strip index home+2) goes to the front.
    assert!(app.move_tab(home + 2, home));
    assert_eq!(session_titles(&app), ["C", "A", "B"]);
    // Home and pages are not session tabs.
    if app.home_tab() {
        assert!(!app.move_tab(0, 1));
    }
    assert!(!app.move_tab(home, home));
}

#[test]
fn a_renamed_hosts_open_tabs_take_the_new_name() {
    let mut app = an_app();
    app.paint_frame(WINDOW);
    app.retitle_active("web-1");
    app.rename_open_panes("web-1", "web-one");
    assert_eq!(session_titles(&app)[0], "web-one");
}

#[test]
fn the_choices_of_a_setting_have_words_and_identifiers_keep_theirs() {
    use emuterra_ui::setting_labels::value_label;
    assert_eq!(
        value_label("general.start_tab", "browser"),
        "Session browser"
    );
    assert_eq!(value_label("ssh.password_policy", "always"), "Always save");
    assert_eq!(value_label("ssh.password_policy", "ask"), "Ask each time");
    assert_eq!(value_label("ssh.password_policy", "never"), "Never save");
    // An identifier is shown as it is.
    assert_eq!(value_label("ssh.keygen_type", "ed25519"), "ed25519");
}

#[test]
fn a_move_is_a_path_inside_the_same_side() {
    use emuterra_ui::file_ops_dialog::move_target;
    assert_eq!(
        move_target(false, "/srv/a", "x.txt", "/srv/b/").unwrap(),
        "/srv/b/x.txt"
    );
    assert_eq!(
        move_target(false, "/srv/a", "x.txt", "y.txt").unwrap(),
        "/srv/a/y.txt"
    );
    assert!(move_target(false, "/srv/a", "x.txt", "/srv/a/x.txt").is_err());
    assert!(move_target(false, "/srv/a", "x.txt", "  ").is_err());
}

/// A local tab whose shell titles itself by a **path** is named by the shell
/// and the last folder, not the truncated path.
#[test]
fn a_local_tab_with_a_path_title_is_named_by_shell_and_folder() {
    let mut app = an_app();
    app.paint_frame(WINDOW);
    // Windows cmd titles itself by its executable path.
    app.active_session_mut()
        .expect("a session")
        .terminal_mut()
        .advance(b"\x1b]0;C:\\WINDOWS\\system32\\cmd.exe\x07");
    let titles = session_titles(&app);
    assert_eq!(
        titles[0], "cmd — system32",
        "the tab is named by the shell and the folder, not the raw path: {titles:?}"
    );
}

/// The folder is the working directory the shell reports, and the **tooltip**
/// says the full path.
#[test]
fn a_local_tabs_folder_is_the_cwd_and_the_tooltip_says_the_path() {
    let mut app = an_app();
    app.paint_frame(WINDOW);
    {
        let term = app.active_session_mut().expect("a session").terminal_mut();
        term.advance(b"\x1b]0;C:\\Users\\user\\emuterra\x07");
        term.advance(b"\x1b]7;file://localhost/C:/Users/user/emuterra\x07");
    }
    let titles = session_titles(&app);
    assert!(
        titles[0].ends_with("emuterra"),
        "the folder is the working directory: {titles:?}"
    );
    assert!(
        !titles[0].contains("\\"),
        "the tab is not the raw path: {titles:?}"
    );
    // The pointer rests on the tab: the tooltip says the whole path.
    let map = app.refresh_hits(WINDOW);
    let index = emuterra_ui::tabs::tab_of_session(app.home_tab(), 0);
    let band = map
        .tabs
        .iter()
        .find(|s| s.hit == emuterra_ui::chrome::Hit::Tab(index))
        .expect("the session tab has a band")
        .band;
    app.on_pointer_moved(band.x + band.w * 0.25, band.y + band.h * 0.5);
    let tip = app.tooltip().expect("the local tab has a tooltip");
    assert!(
        tip.text.contains("emuterra") && tip.text.contains("C:"),
        "the tooltip says the full path: {}",
        tip.text
    );
}

/// Puts the pointer in the middle of the first session tab's title and asks
/// what the tooltip says.
fn tab_tooltip(app: &mut TerminalApp) -> Option<String> {
    let map = app.refresh_hits(WINDOW);
    let index = emuterra_ui::tabs::tab_of_session(app.home_tab(), 0);
    let band = map
        .tabs
        .iter()
        .find(|s| s.hit == emuterra_ui::chrome::Hit::Tab(index))
        .expect("the session tab has a band")
        .band;
    app.on_pointer_moved(band.x + band.w * 0.25, band.y + band.h * 0.5);
    app.tooltip().map(|tip| tip.text)
}

#[test]
fn a_cut_tab_title_is_whole_in_the_tooltip_and_a_whole_one_has_none() {
    let mut app = an_app();
    app.set_window_size(WINDOW);
    app.paint_frame(WINDOW);
    name_tabs(&mut app, &["short"]);
    assert_eq!(tab_tooltip(&mut app), None);
    let long = "a very long title of a session that no tab is wide enough to show in full";
    name_tabs(&mut app, &[long]);
    assert_eq!(tab_tooltip(&mut app).as_deref(), Some(long));
}

#[test]
fn a_cut_pane_header_is_whole_in_the_tooltip_and_a_whole_one_has_none() {
    let mut app = an_app();
    app.set_window_size(WINDOW);
    app.paint_frame(WINDOW);
    assert!(app.split_pane(emuterra_ui::split::SplitAxis::Vertical));
    let over = |app: &mut TerminalApp| {
        app.refresh_hits(WINDOW);
        let band = app.pane_headers(WINDOW)[0].band;
        app.on_pointer_moved(band.x + band.w * 0.5, band.y + band.h * 0.5);
        app.tooltip().map(|tip| tip.text)
    };
    assert_eq!(over(&mut app), None);
    let mut app = app.with_local_shell(format!("{}.exe", "long-shell-name-".repeat(8)).into());
    let whole = app.pane_headers(WINDOW)[0].text.clone();
    assert!(whole.len() > 100, "{whole}");
    assert_eq!(over(&mut app), Some(whole));
}
