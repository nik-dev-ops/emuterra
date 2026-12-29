//! The window's **search**.
//!
//! ## What is being claimed
//!
//! The window's search is the **engine** of `emuterra-termcore`, and these are the
//! claims a person makes about it:
//!
//! * `Enter` goes to the **older** match and `Shift+Enter` to the **newer** one,
//!   and both wrap;
//! * **every** match on the screen is highlighted, and the one the view is on has
//!   a colour of its own;
//! * a pattern that does not compile says why and searches **nothing**;
//! * a history of a hundred thousand lines is read over **several frames** — one
//!   block per frame — and the status strip says that the search is still running;
//! * the bar shows the two switches (`.*` and `Aa`), so a person can see what was
//!   searched;
//! * `Esc` drops the highlights;
//!
//! ## The fixtures
//!
//! The app is built over the **schema's** metrics, not over `for_test`'s: the two
//! match colours have to be **different** for "the current match has a colour of
//! its own" to be a claim about anything.

use emuterra_termcore::KeyCode;
use emuterra_termgpu::pipeline::CellHighlight;
use emuterra_ui::app::TerminalApp;

/// A key with `Ctrl` held down.
fn ctrl(code: KeyCode) -> emuterra_termcore::Key {
    emuterra_termcore::Key {
        code,
        shift: false,
        ctrl: true,
        alt: false,
    }
}

/// The schema, which is also what a window with no `settings.toml` draws with.
fn settings() -> emuterra_session::Settings {
    emuterra_session::Settings::default()
}

/// The bundled font, loaded for the window's own measuring.
fn font_bytes() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font")
}

/// An application whose terminal already holds `count` lines of history.
///
/// `MARK-000` … `MARK-{count-1}`, oldest first, fed **into the grid** rather than
/// into a shell: the bytes go through the same parser a shell's output would, so
/// the history is real, and nothing about the test depends on a shell answering in
/// time.
fn an_app_holding(count: usize) -> TerminalApp {
    an_app_with(24, None, count)
}

/// The same, over a terminal of `rows` rows and a scrollback of `limit` lines.
///
/// The **scrollback's limit** is what makes the history trim, and the trim is what
/// the two stable-identity tests are about.
fn an_app_with(rows: u16, limit: Option<usize>, count: usize) -> TerminalApp {
    let mut s = settings();
    if let Some(limit) = limit {
        s.set("terminal.scrollback_lines", &limit.to_string())
            .expect("terminal.scrollback_lines is an integer");
    }
    let font = font_bytes();
    let mut app = TerminalApp::with_session(
        "hosts",
        emuterra_ui::session::Session::spawn_local_with(&s, None, 20, rows).expect("a local shell"),
        // The **schema's** metrics: the two match colours come from
        // `terminal.search_match` and `terminal.search_current`, and a test that
        // cannot tell them apart is a test of nothing.
        emuterra_termgpu::RenderMetrics::from_settings(&s),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&s),
    );
    let terminal = app
        .active_session_mut()
        .expect("a pane with a session")
        .terminal_mut();
    for i in 0..count {
        terminal.advance(format!("MARK-{i:03}\r\n").as_bytes());
    }
    app
}

/// The highlights the window would draw for the pane.
fn highlights(app: &TerminalApp) -> Vec<CellHighlight> {
    app.search_highlights(0)
}

// ---------------------------------------------------------------- the keys ----

#[test]
fn enter_goes_older_and_shift_enter_newer() {
    let mut app = an_app_holding(60);
    app.toggle_search();
    app.search_field_mut().set_text("MARK");
    assert!(app.run_search(), "the newest line matched");

    let first = app.search_current().expect("a current match");
    assert_eq!(app.search_position(), Some((1, 60)), "and it is `1 of 60`");

    // `Enter` is the **older** one: the list is newest-first, so the older match
    // is the one after it.
    assert!(app.run_search(), "and there is an older one");
    let second = app.search_current().expect("a second match");
    assert!(
        second.start.line < first.start.line,
        "`Enter` moves towards older output: {first:?} then {second:?}"
    );
    assert_eq!(app.search_position(), Some((2, 60)));

    // `Shift+Enter` is the **newer** one, and it goes back.
    app.advance_search(false);
    let back = app.search_current().expect("the newer match");
    assert_eq!(
        back.start.line, first.start.line,
        "`Shift+Enter` moves back towards the newer output"
    );
    assert_eq!(app.search_position(), Some((1, 60)));

    // And it **wraps**: from the newest, `Shift+Enter` goes to the oldest.
    app.advance_search(false);
    let oldest = app.search_current().expect("the oldest match");
    assert!(
        oldest.start.line < back.start.line,
        "the wrap is a wrap: the oldest match is older than the newest"
    );
}

// ------------------------------------------------------------ the colours ----

#[test]
fn every_match_on_screen_is_highlighted() {
    let mut app = an_app_holding(60);
    app.toggle_search();
    app.search_field_mut().set_text("MARK");
    assert!(app.run_search());

    let list = highlights(&app);
    assert!(
        !list.is_empty(),
        "the matches on the screen are drawn — a search that marks one row and \
         leaves the rest of the hits invisible is a search a person cannot use"
    );
    // Every match that is **on the screen** has a highlight, and no highlight is
    // drawn for a match that is not there.
    let grid = app.active_session().expect("a pane").terminal().grid();
    let on_screen = app
        .search_matches()
        .iter()
        .filter(|m| {
            // The match is on the screen when its line is one of the screen's rows.
            m.start.line.0 >= grid.scrollback_len() as u64
                && m.start.line.0 < grid.scrollback_len() as u64 + grid.rows() as u64
        })
        .count();
    assert_eq!(
        list.len(),
        on_screen,
        "one highlight per match on the screen: {on_screen} matches, {} highlights",
        list.len()
    );
}

#[test]
fn the_current_match_has_its_own_colour() {
    let mut app = an_app_holding(60);
    app.toggle_search();
    app.search_field_mut().set_text("MARK");
    assert!(app.run_search());

    let list = highlights(&app);
    let colours: Vec<[f32; 4]> = list.iter().map(|h| h.bg).collect();
    assert!(
        colours.contains(&app.metrics.search_current_color),
        "the current match is drawn in `terminal.search_current`"
    );
    assert!(
        colours.contains(&app.metrics.search_match_color),
        "and the other matches in `terminal.search_match`"
    );
    assert_ne!(
        app.metrics.search_current_color, app.metrics.search_match_color,
        "the two colours are different, or the current match has no colour of its own"
    );
    // The **text** over both is the terminal's own background, because the two are
    // light colours and the text on them has to be readable.
    for h in &list {
        assert_eq!(
            h.fg,
            Some(app.metrics.background),
            "the text over a match is the terminal's own background"
        );
    }
}

// --------------------------------------------------------------- the bar ----

#[test]
fn the_bar_shows_regex_and_case() {
    // The bar **shows** the two switches, so a person can see what was searched: a
    // search for `1.2` that found something else is a person who did not know the
    // pattern was a regular expression.
    let cfg = emuterra_ui::chrome::ChromeConfig::from_settings(&settings());
    let l = emuterra_ui::chrome::layout((1200, 800), &cfg);
    let font = font_bytes();
    let face = emuterra_termgpu::atlas::load_font(&font).expect("the font loads");
    let m = emuterra_ui::chrome::Measurer::new(&face, cfg.font_px);

    // The two labels, and the room they take: the needle is ellipsized before
    // them, and a bar that drew them over the text would be a bar that hides the
    // search.
    assert_eq!(emuterra_ui::chrome::SEARCH_REGEX_LABEL, ".*");
    assert_eq!(emuterra_ui::chrome::SEARCH_CASE_LABEL, "Aa");
    let switches = emuterra_ui::chrome::search_switches_width(&m);
    assert!(switches > 0.0, "the two switches take room in the bar");

    // And the bar **draws** them: the painted labels carry both words, and the one
    // that is on is in the accent colour.
    let painted = paint_the_bar(&cfg, &l, &face, true, true);
    let texts: Vec<&str> = painted.labels.iter().map(|l| l.text.as_str()).collect();
    assert!(
        texts.iter().any(|t| t.contains(".*")),
        "the bar shows the regular-expression switch: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.contains("Aa")),
        "and the case-sensitive one: {texts:?}"
    );
    let accents = painted
        .labels
        .iter()
        .filter(|l| l.color == cfg.accent)
        .count();
    assert!(
        accents >= 2,
        "and the ones that are on are in the accent colour: {accents}"
    );
}

/// The search bar, painted, with the two switches as they are given.
fn paint_the_bar(
    cfg: &emuterra_ui::chrome::ChromeConfig,
    l: &emuterra_ui::chrome::Layout,
    face: &fontdue::Font,
    regex: bool,
    case_sensitive: bool,
) -> emuterra_termgpu::pipeline::Chrome {
    let state = a_state_with_a_search(regex, case_sensitive);
    let mut no_icons = |_: emuterra_ui::icons::IconId, _: u32| None;
    let map = emuterra_ui::chrome::hit_map(face, l, cfg, &state, 0.0);
    emuterra_ui::chrome::paint(face, &mut no_icons, l, cfg, &state, &map)
}

/// A window state with nothing in it but the search bar.
fn a_state_with_a_search(
    regex: bool,
    case_sensitive: bool,
) -> emuterra_ui::chrome::ChromeState<'static> {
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
        menu: &[],
        toolbar: &[],
        tabs: &[],

        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree: &[],
        sftp: None,
        tunnels: None,
        macros: None,
        uncollapsed: &[],
        sessions_empty: None,
        selected_row: None,
        status: emuterra_ui::chrome::StatusStrip {
            has_details: false,
            latency_ms: None,
            legacy: None,
            tunnels: 0,
            recording: None,
            focused: false,
            serial: None,
            path: None,
            hover_url: None,
            connected: Some(true),
            endpoint: "emuterra".into(),
            user: "root".into(),
            history: None,
            note: String::new(),
            broadcast: None,
            mcp_call: None,
            time: "12:00:00".into(),
        },
        sidebar_search: None,
        home: None,
        overlay: &[],
        context: None,
        menu_bar: None,
        tooltip: None,
        hovered: None,
        pressed: None,
        side_tab: emuterra_ui::chrome::SideTab::Sessions,
        dividers: &[],
        pane_bands: &[],
        scrollbar: emuterra_ui::chrome::Scrollbar {
            history: 400,
            rows: 24,
            viewport_top: 12,
            unseen: 7,
            visible: true,
        },
        search: Some(emuterra_ui::chrome::SearchBar {
            needle: "error",
            // The **field's** caret — at the end of the needle.
            caret: "error".chars().count(),
            regex,
            case_sensitive,
            count: Some((1, 3)),
            ticks: &[],
            highlight: None,
        }),
        modal: None,
        tab_scroll: 0,
        tiles: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
    }
}

// ------------------------------------------------------------ the pattern ----

#[test]
fn a_bad_pattern_says_why_and_searches_nothing() {
    // The **regex** switch is on, so the pattern is a regular expression — and a
    // broken one.
    let mut s = settings();
    s.set("ui.search_regex", "true")
        .expect("ui.search_regex is a boolean");
    let font = font_bytes();
    let mut app = TerminalApp::with_session(
        "hosts",
        emuterra_ui::session::Session::spawn_local_with(&s, None, 80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::from_settings(&s),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&s),
    );
    {
        let terminal = app
            .active_session_mut()
            .expect("a pane with a session")
            .terminal_mut();
        terminal.advance(b"MARK-000\r\n");
    }
    app.toggle_search();
    app.search_field_mut().set_text("[");
    assert!(!app.run_search(), "nothing matched");
    assert!(
        app.note().contains("regex parse error"),
        "and the crate's own message is on the status strip: {:?}",
        app.note()
    );
    assert!(
        app.search_matches().is_empty() && app.search_current().is_none(),
        "and nothing was searched: a pattern that does not compile is not a literal"
    );
    assert!(highlights(&app).is_empty(), "and there is nothing to draw");
}

// ------------------------------------------------------------- the frames ----

#[test]
fn a_large_history_is_searched_over_several_frames() {
    // The search must not read them all at once.
    let mut app = an_app_holding(100_000);
    app.toggle_search();
    app.search_field_mut().set_text("MARK-000");
    app.run_search();

    let block = settings()
        .get_int("ui.search_block_rows")
        .expect("ui.search_block_rows is in the schema") as usize;
    assert_eq!(block, 1000, "the block is a thousand rows");
    assert!(
        app.search_rows_read() <= block,
        "the first frame read at most one block: {}",
        app.search_rows_read()
    );
    assert!(
        app.note().contains("still searching"),
        "and the status strip says the search is still running: {:?}",
        app.note()
    );

    // The next frames read more, and the count grows while it runs.
    app.tick_search();
    assert!(
        app.search_rows_read() > block,
        "the next frame read more of the history: {}",
        app.search_rows_read()
    );
    assert!(
        app.note().contains("still searching"),
        "and it is still running: {:?}",
        app.note()
    );
}

// -------------------------------------------------------------- the escape ----

#[test]
fn esc_drops_the_highlights() {
    let mut app = an_app_holding(60);
    app.toggle_search();
    app.search_field_mut().set_text("MARK");
    assert!(app.run_search());
    assert!(
        !highlights(&app).is_empty(),
        "the matches are drawn while the search is open"
    );

    app.close_search();
    assert!(
        highlights(&app).is_empty(),
        "`Esc` drops the highlights: a closed search that leaves its marks on the \
         text is a search a person cannot get rid of"
    );
    assert!(
        app.search_matches().is_empty() && app.search_current().is_none(),
        "and the matches went with them"
    );
}

// ------------------------------------------------------- the stable line ----

#[test]
fn a_match_stays_on_its_text_when_the_history_is_trimmed() {
    // One row of screen, so every line pushed goes into the history, and a
    // history of six lines, so the limit trims as the output arrives.
    let mut app = an_app_with(1, Some(6), 0);
    {
        let terminal = app
            .active_session_mut()
            .expect("a pane with a session")
            .terminal_mut();
        terminal.advance(b"aaa\r\nneedle\r\nccc\r\n");
    }
    app.toggle_search();
    app.search_field_mut().set_text("needle");
    assert!(app.run_search(), "the line is in the history");
    let id = app.search_current().expect("a current match").start.line;

    // More output, until the history has trimmed one line: the limit trims the
    // oldest line and every line after it moves one place nearer the front. An
    // **index** slides here; the id does not.
    {
        let terminal = app
            .active_session_mut()
            .expect("a pane with a session")
            .terminal_mut();
        let mut pushed = 0;
        while terminal.grid().first_line_id().0 == 0 && pushed < 20 {
            terminal.advance(b"ddd\r\n");
            pushed += 1;
        }
        assert!(
            pushed < 20,
            "the history really was trimmed: the oldest line went away"
        );
    }
    app.tick_search();

    let grid = app.active_session().expect("a pane").terminal().grid();
    let line = grid
        .line(id)
        .expect("the needle's line is still there — it was not the one trimmed");
    assert_eq!(
        line.text(line.visible(grid.cols())).trim_end(),
        "needle",
        "the match is still on the text it matched"
    );
    let current = app.search_current().expect("the match is still current");
    assert_eq!(
        current.start.line, id,
        "and the window's match still names that line"
    );

    // And the window's **own** arithmetic agrees: the view is on the line the match
    // names. A match that was kept as an **index** would scroll the view one line
    // off, and the person would be reading the wrong text.
    assert!(app.run_search(), "the search is still on the needle");
    assert!(
        app.pane_contains(0, "needle"),
        "and the view is on the line the match names"
    );
}

#[test]
fn a_match_whose_line_is_gone_is_dropped_and_not_moved() {
    let mut app = an_app_with(1, Some(6), 0);
    {
        let terminal = app
            .active_session_mut()
            .expect("a pane with a session")
            .terminal_mut();
        terminal.advance(b"aaa\r\nneedle\r\nccc\r\n");
    }
    app.toggle_search();
    app.search_field_mut().set_text("needle");
    assert!(app.run_search(), "the line is in the history");
    assert_eq!(app.search_matches().len(), 1, "and it is the only match");
    let id = app.search_current().expect("a current match").start.line;

    // More output, until the needle's own line is trimmed away.
    {
        let terminal = app
            .active_session_mut()
            .expect("a pane with a session")
            .terminal_mut();
        let mut pushed = 0;
        while terminal.grid().line(id).is_some() && pushed < 40 {
            terminal.advance(b"ddd\r\n");
            pushed += 1;
        }
        assert!(
            terminal.grid().line(id).is_none(),
            "the needle's line really was trimmed away"
        );
    }
    app.tick_search();

    assert!(
        app.search_matches().is_empty(),
        "the match whose line is gone is dropped: {:?}",
        app.search_matches()
    );
    assert!(
        app.search_current().is_none(),
        "and it is not moved onto another line's text"
    );
    assert!(
        highlights(&app).is_empty(),
        "and there is nothing left to draw"
    );
}

// ------------------------------------------------- the bar's two switches ----

/// The two switches are **controls**, not labels.
///
/// This test keeps
/// the targets there.
#[test]
fn the_two_switches_are_clickable_and_change_the_search() {
    const WINDOW: (u32, u32) = (900, 700);
    let mut app = an_app_holding(20);
    app.toggle_search();
    app.search_field_mut().set_text("MARK");
    assert!(app.run_search(), "the search found its matches");
    app.refresh_hits(WINDOW);

    let map = app.hit_map();
    let regex = map
        .search_regex
        .as_ref()
        .expect("the open bar gives `.*` a target");
    assert!(
        map.search_case.is_some(),
        "the open bar gives `Aa` a target"
    );
    let centre = |b: &emuterra_ui::chrome::Band| (b.x + b.w / 2.0, b.y + b.h / 2.0);

    let (x, y) = centre(&regex.band);
    assert_eq!(
        app.click_at(x, y),
        emuterra_ui::chrome::Hit::SearchRegex,
        "the click on `.*` did not answer the switch"
    );
    assert!(app.search_regex_enabled(), "`.*` did not turn on");
    assert!(
        !app.search_matches().is_empty(),
        "the pattern was not searched again as a regular expression: {}",
        app.note()
    );

    app.refresh_hits(WINDOW);
    let map = app.hit_map();
    let case_band = map
        .search_case
        .as_ref()
        .expect("the bar still gives `Aa` a target")
        .band;
    let (x, y) = centre(&case_band);
    assert_eq!(
        app.click_at(x, y),
        emuterra_ui::chrome::Hit::SearchCase,
        "the click on `Aa` did not answer the switch"
    );
    assert!(
        app.search_case_sensitive_enabled(),
        "`Aa` did not turn on: {}",
        app.note()
    );

    // And with the bar closed there is nothing to click: a target for something
    // that is not drawn is a click that does nothing.
    app.close_search();
    app.refresh_hits(WINDOW);
    let map = app.hit_map();
    assert!(map.search_regex.is_none(), "a closed bar kept `.*`");
    assert!(map.search_case.is_none(), "a closed bar kept `Aa`");
}

// ------------------------------------------- it always ends ----

#[test]
fn a_search_in_a_big_history_ends_and_never_spins_forever() {
    // `seq 1 100000` at the defaults: 2 000 hot lines, the rest in compressed
    // blocks. A needle that lives beyond the cap must end in "no match", and a
    // needle inside the cap must be found — never "still searching" forever.
    let mut app = an_app_holding(100_000);
    app.toggle_search();
    app.search_field_mut().set_text("MARK-050000");
    app.run_search();
    let mut frames = 0;
    while app.note().contains("still searching") {
        app.tick_search();
        frames += 1;
        assert!(frames < 500, "the search never ended: {:?}", app.note());
    }
    assert!(
        !app.note().contains("still searching"),
        "ended: {:?}",
        app.note()
    );
}

// ------------------------------------ the whole scrollback ----

#[test]
fn every_line_of_a_seq_history_is_found_through_the_window() {
    // `seq 1 100000` at the defaults (50 000 lines of scrollback). The lines the
    // wheel reaches must be the lines the search finds.
    let mut app = an_app_holding(0);
    {
        let terminal = app
            .active_session_mut()
            .expect("a pane with a session")
            .terminal_mut();
        let mut text = String::new();
        for i in 1..=100_000 {
            text.push_str(&format!("{i}\r\n"));
        }
        terminal.advance(text.as_bytes());
    }
    for needle in [
        "99500", "99100", "99000", "98500", "95000", "90000", "60000",
    ] {
        app.toggle_search();
        app.search_field_mut().set_text(needle);
        app.run_search();
        let mut frames = 0;
        while app.note().contains("still searching") {
            app.tick_search();
            frames += 1;
            assert!(frames < 2000, "the search never ended: {:?}", app.note());
        }
        assert!(
            !app.note().contains("no match"),
            "{needle} is in the history: {:?}",
            app.note()
        );
        app.toggle_search();
    }
}

// ------------------------------------------------- the needle and the answers ---

/// **A pasted needle is a new question.**
///
/// The matches are the answers to *one* question, and every route that changes
/// the needle has to drop them: the typed ones and the deleted ones already
/// did, and the **clipboard's** did not. A person who searched `MARK`, replaced
/// the needle with `MARK-001` and pressed `Shift+Enter` was taken to the
/// matches of the **old** needle and told the position with the **new** one.
#[test]
fn a_pasted_needle_drops_the_old_matches() {
    let mut app = an_app_holding(60).with_clipboard(Box::new(
        emuterra_ui::clipboard::MemoryClipboard::holding("MARK-001"),
    ));
    app.toggle_search();
    app.search_field_mut().set_text("MARK");
    assert!(app.run_search(), "the newest line matched");
    assert!(
        !app.search_matches().is_empty(),
        "and there are matches to go wrong"
    );

    // `Ctrl+A` selects the needle and `Ctrl+V` replaces it with the
    // clipboard's text — the route that used to keep the old answers.
    assert!(app.search_press(ctrl(KeyCode::Char('a'))), "`Ctrl+A`");
    assert!(app.search_press(ctrl(KeyCode::Char('v'))), "`Ctrl+V`");

    assert_eq!(
        app.search_field().value(),
        "MARK-001",
        "the needle is the pasted one"
    );
    assert!(
        app.search_matches().is_empty(),
        "and the old answers are gone: {:?}",
        app.search_matches()
    );
    assert!(
        app.search_position().is_none(),
        "there is no position either: the old question was dropped whole"
    );
}

/// The other direction of `Enter` is the same: after a paste, `Shift+Enter`
/// asks the **new** question instead of walking the old answers.
#[test]
fn a_pasted_needle_is_searched_again_by_shift_enter() {
    let mut app = an_app_holding(60).with_clipboard(Box::new(
        emuterra_ui::clipboard::MemoryClipboard::holding("MARK-001"),
    ));
    app.toggle_search();
    app.search_field_mut().set_text("MARK");
    assert!(app.run_search());

    app.search_press(ctrl(KeyCode::Char('a')));
    app.search_press(ctrl(KeyCode::Char('v')));

    // `Shift+Enter` is the **newer** match; the answers it walks are the
    // ones of the needle that is in the field now.
    assert!(app.advance_search(false), "the new needle has a match");
    let position = app.search_position().expect("a position");
    assert_eq!(
        position.1, 1,
        "and only the new needle's match is counted: {position:?}"
    );
}

/// The **selection** is not an edit: `Ctrl+A` alone changes no value, and the
/// answers the person is reading stay.
#[test]
fn selecting_the_needle_keeps_the_matches() {
    let mut app = an_app_holding(60);
    app.toggle_search();
    app.search_field_mut().set_text("MARK");
    assert!(app.run_search());
    let before = app.search_matches().len();

    assert!(app.search_press(ctrl(KeyCode::Char('a'))), "`Ctrl+A`");

    assert_eq!(
        app.search_matches().len(),
        before,
        "the selection is not an edit, and the answers stand"
    );
}
