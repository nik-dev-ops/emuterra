//! The menus that open.
//!
//! ## What this file is
//!
//! The menu bar's seven labels open a drop-down, *View → Show sidebar* is a **checked**
//! row that collapses and restores the sidebar, the chord does the same, the sidebar's
//! edge has a **tooltip**, and a key the open menu does not own closes it and is
//! consumed.
//!
//! The claims are made against **the window's own state** — the open menu's rows, the
//! sidebar's flag, the note — and not against a copy of the rules, so a change to the
//! code that breaks the behaviour breaks a test here.

use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::{self, ChromeSource, Hit};

/// The schema, which is also what a window with no `settings.toml` draws with.
fn settings() -> emuterra_session::Settings {
    emuterra_session::Settings::default()
}

/// The **English** text of a row's catalogue key.
///
/// The menu table holds the key and the catalogue holds the sentence (one home,
/// `assets/i18n/en.ftl`). The letters and the parity table were chosen against
/// the English, so the tests that ask about them read it from the catalogue.
fn english(key: &str) -> String {
    static ENGLISH: std::sync::LazyLock<emuterra_session::i18n::Catalogue> =
        std::sync::LazyLock::new(|| {
            emuterra_session::i18n::builtin("en").expect("the English catalogue")
        });
    ENGLISH
        .get(key)
        .unwrap_or_else(|| panic!("`{key}` is not in the English catalogue"))
        .to_string()
}

/// An application with the real settings and the real font.
fn an_app() -> TerminalApp {
    let s = settings();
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
        chrome::ChromeConfig::from_settings(&s),
    )
    .with_tree(Vec::new(), "hosts".to_string())
}

/// The window's own size, for the hit map.
const SIZE: (u32, u32) = (1400, 900);

/// The window as the **painter** sees it, with one drop-down open.
///
/// The state is built by hand rather than taken from the application, because the
/// painter is a pure function and the claim is about what it draws. Every field is
/// filled with the state a window with no sessions and no output is in.
fn a_state<'a>(
    open: &'a emuterra_ui::menu_bar::OpenMenu,
    menu: &'a [String],
    toolbar: &'a [emuterra_ui::chrome::ToolbarButton],
    hovered: Option<Hit>,
) -> chrome::ChromeState<'a> {
    a_state_with_alt(open, menu, toolbar, hovered, false)
}

/// The same state, with the window's own modifier fact chosen by the caller.
///
/// The mnemonic's underline is the one thing the painter draws from `alt_held`,
/// so the drawing test has to be able to say "held" — and a default of `false`
/// everywhere else keeps every other test in the file on the bar a window with
/// no keyboard in it draws.
fn a_state_with_alt<'a>(
    open: &'a emuterra_ui::menu_bar::OpenMenu,
    menu: &'a [String],
    toolbar: &'a [emuterra_ui::chrome::ToolbarButton],
    hovered: Option<Hit>,
    alt_held: bool,
) -> chrome::ChromeState<'a> {
    chrome::ChromeState {
        // The **Hosts page** and the **Keybindings page**: no page is
        // showing in a state that is built by hand.
        hosts_page: None,
        keybindings_page: None,
        help_page: None,
        diagnostics_page: None,
        commands_page: None,
        form_page: None,
        notices: &[],
        alt_held,
        tree_has_keyboard: false,
        focused_tab: None,
        focused_side_tab: None,
        sftp: None,
        tunnels: None,
        macros: None,
        dividers: &[],
        pane_bands: &[],
        menu_bar: Some(open),
        tooltip: None,
        menu,
        toolbar,
        tabs: &[],

        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree: &[],
        uncollapsed: &[],
        sessions_empty: None,
        selected_row: None,
        status: chrome::StatusStrip {
            has_details: false,
            latency_ms: None,
            legacy: None,
            tunnels: 0,
            recording: None,
            focused: false,
            serial: None,
            path: None,
            hover_url: None,
            connected: None,
            endpoint: String::new(),
            user: String::new(),
            history: None,
            note: String::new(),
            broadcast: None,
            mcp_call: None,
            time: String::new(),
        },
        sidebar_search: None,
        home: None,
        overlay: &[],
        context: None,
        hovered,
        pressed: None,
        side_tab: chrome::SideTab::Sessions,
        scrollbar: chrome::Scrollbar::default(),
        search: None,
        modal: None,
        tab_scroll: 0,
        tiles: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
    }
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

/// A named key, with no modifier held.
fn named(n: winit::keyboard::NamedKey) -> emuterra_termcore::Key {
    emuterra_ui::app::key_from(
        winit::keyboard::Key::Named(n),
        winit::keyboard::ModifiersState::empty(),
    )
}

/// **Every** menu-bar label opens a panel.
///
/// The claim is simple: a menu bar whose labels do nothing
/// is a picture of a menu bar. Every one of the seven opens a drop-down, and the
/// drop-down has rows in it — a panel with no rows is a panel that says nothing.
#[test]
fn every_menu_bar_label_opens_a_panel_with_rows_in_it() {
    for label in chrome::MENU_ITEMS.iter() {
        let mut app = an_app();
        assert!(
            app.run_chrome_action(ChromeSource::Menu, label),
            "the menu bar's {label} did not open"
        );
        assert_eq!(
            app.open_menu_label(),
            Some(*label),
            "the menu bar's {label} opened somebody else's menu"
        );
        let rows = app.open_menu_rows();
        assert!(!rows.is_empty(), "the {label} menu opened an empty panel");
    }
}

/// And the labels are the **bar's**, in the bar's order.
///
/// The table and the list are two things that have to agree, and the only thing that
/// connects them is this assertion: a menu whose label is not on the bar is a menu
/// nobody can open.
#[test]
fn the_menus_are_the_menu_bar_s_labels_in_its_order() {
    let labels: Vec<&str> = emuterra_ui::menu_bar::MENUS
        .iter()
        .map(|m| m.label)
        .collect();
    let bar: Vec<&str> = chrome::MENU_ITEMS.to_vec();
    assert_eq!(labels, bar);
}

/// The bar's seven letters are seven **different** letters, and each one is a
/// letter its own label carries.
///
/// The second half is the one a table can get wrong without noticing: a typo in
/// `mnemonic` would draw the underline under no glyph at all (the painter asks
/// `str::find`), and `Alt` + that letter would open a menu whose label never shows
/// the key.
#[test]
fn every_menu_has_a_mnemonic_and_they_are_different() {
    let mut letters = Vec::new();
    for m in emuterra_ui::menu_bar::MENUS.iter() {
        assert!(
            m.label.contains(m.mnemonic),
            "`{}` answers to `{}`, which its own label does not carry",
            m.label,
            m.mnemonic
        );
        assert_eq!(
            emuterra_ui::menu_bar::mnemonic_of(m.label),
            Some(m.mnemonic),
            "`mnemonic_of` and the table disagree about `{}`",
            m.label
        );
        letters.push(m.mnemonic.to_ascii_lowercase());
    }
    letters.sort_unstable();
    letters.dedup();
    assert_eq!(
        letters.len(),
        7,
        "the seven menus do not answer to seven different letters: {letters:?}"
    );
}

/// The letters a Windows user expects, and the two collisions resolved by the
/// table: `Tools` answers to its `o` because `Terminal` has `T`, and `Settings`
/// to its `e` because `Sessions` has `S`.
#[test]
fn the_mnemonic_is_the_letter_the_label_carries() {
    for (label, letter) in [
        ("Terminal", 'T'),
        ("Sessions", 'S'),
        ("View", 'V'),
        ("Tools", 'o'),
        ("Settings", 'e'),
        ("Macros", 'M'),
        ("Help", 'H'),
    ] {
        assert_eq!(
            emuterra_ui::menu_bar::mnemonic_of(label),
            Some(letter),
            "the {label} menu's mnemonic"
        );
        assert_eq!(
            emuterra_ui::menu_bar::menu_for_mnemonic(letter).map(|m| m.label),
            Some(label),
            "`Alt+{letter}` must open {label}"
        );
    }
    assert_eq!(
        emuterra_ui::menu_bar::mnemonic_of("Nothing"),
        None,
        "a label that is not on the bar has no mnemonic"
    );
    assert_eq!(
        emuterra_ui::menu_bar::menu_for_mnemonic('z'),
        None,
        "no menu answers to a letter that is not in the table"
    );
    // The lookup is case-insensitive, which is what the function's own doc
    // claims: the character winit reports follows the layout and `Shift`, so
    // `Alt+Shift+O` and `Alt+o` are one gesture.
    assert_eq!(
        emuterra_ui::menu_bar::menu_for_mnemonic('O').map(|m| m.label),
        Some("Tools"),
        "a capital `O` must find the Tools menu"
    );
    assert_eq!(
        emuterra_ui::menu_bar::menu_for_mnemonic('t').map(|m| m.label),
        Some("Terminal"),
        "a lower-case `t` must find the Terminal menu"
    );
    assert_eq!(
        emuterra_ui::menu_bar::menu_for_mnemonic('E').map(|m| m.label),
        Some("Settings"),
        "a capital `E` must find the Settings menu"
    );
}

/// A row that is **not built** is drawn disabled, with its phase.
///
/// The two halves are separate claims and both are needed: a row that says it is not
/// built but is drawn like a working row is a promise, and a row that is drawn
/// disabled with no reason is a mystery.
#[test]
fn a_row_that_is_not_built_is_disabled_and_names_its_phase() {
    for menu in emuterra_ui::menu_bar::MENUS.iter() {
        for row in menu.entries.iter() {
            let Some(why) = row.disabled_reason() else {
                continue;
            };
            // A row that does nothing keeps **saying so**, and the sentence it
            // says is not empty: a disabled row with a blank column is a row a
            // person cannot tell from a broken one.
            assert!(
                !why.trim().is_empty(),
                "{} is disabled and says nothing about why",
                row.label_key
            );
            assert!(
                why.contains("phase "),
                "{} is disabled and says `{why}`, which names no phase",
                row.label_key
            );
        }
    }
}

/// **No menu offers one command twice**.
///
/// ## The rule, and why it is scoped to one menu
///
/// Two rows of **one** menu that carry the same action are the same operation
/// under two names: a person who sees both cannot tell them apart, and one of
/// them is a mistake. **Across** menus the same action is allowed — a door onto
/// a feature is not a duplicate of another door onto it — so the rule is asked of
/// each menu's own rows and never of a bar's worth at once.
///
/// ## Every menu, and how the tables are read
///
/// The rule covers **all three** surfaces the window's menus are built from: the
/// bar's seven drop-downs ([`emuterra_ui::menu_bar::MENUS`], 34 rows), the ten
/// **context-menu** tables ([`emuterra_ui::context_menu::Rows::items`], 77 rows),
/// and the **Syntax highlighting** submenu's six built-in names
/// ([`emuterra_ui::context_menu::built_in_items`]). All of the tables are
/// `const`, so the test reads them **after the merge rule** — `Rows::items()`
/// hands back the rows the window draws — and the submenu's list is built at run
/// time from the termcore's preset table, which is the list the panel paints.
///
/// ## The measurement this assertion was written against
///
/// Measured: **34** bar rows, **77** context rows in ten tables and **6** submenu
/// names, and **no** menu of any of them offered one command twice. No row had to
/// move; the assertion is here so the next row that would duplicate one fails the
/// build instead of shipping.
///
/// ## The controls
///
/// The rule is a scope as much as a comparison, so the made-up rows below ask
/// every question it depends on: two rows of one menu with one action **are** a
/// duplicate; the same action in **two** menus is **found** by the cross-menu
/// walk and is **not** a duplicate inside either one; and the within-menu helper
/// has no idea what a menu is — handed both rows at once it reports them, which
/// is why every loop above hands it **one** table.
#[test]
fn no_menu_offers_one_command_twice() {
    use emuterra_ui::context_menu::Rows;
    use emuterra_ui::menu_bar::MenuBarEntry;

    /// The pairs of rows **of one menu** that carry the same action, by index.
    fn twice_within<T, A: PartialEq>(rows: &[T], action: impl Fn(&T) -> A) -> Vec<(usize, usize)> {
        let mut found = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            for (j, other) in rows.iter().enumerate().skip(i + 1) {
                if action(row) == action(other) {
                    found.push((i, j));
                }
            }
        }
        found
    }

    /// The pairs **across two menus** that carry the same action, by index.
    ///
    /// The permitted case: this is what the rule must **not** report as a
    /// duplicate, and the control below proves the walk can see it.
    fn shared_between<T, A: PartialEq>(
        left: &[T],
        right: &[T],
        action: impl Fn(&T) -> A,
    ) -> Vec<(usize, usize)> {
        let mut found = Vec::new();
        for (i, row) in left.iter().enumerate() {
            for (j, other) in right.iter().enumerate() {
                if action(row) == action(other) {
                    found.push((i, j));
                }
            }
        }
        found
    }

    // (a) the bar's seven drop-downs.
    for menu in emuterra_ui::menu_bar::MENUS.iter() {
        let twice = twice_within(menu.entries, |e| e.action);
        assert!(
            twice.is_empty(),
            "the {} menu offers one command twice: {:?}",
            menu.label,
            twice
                .iter()
                .map(|&(i, j)| (menu.entries[i].label_key, menu.entries[j].label_key))
                .collect::<Vec<_>>()
        );
    }

    // (b) the ten context-menu tables, as the window draws them.
    for rows in [
        Rows::Terminal,
        Rows::Host,
        Rows::HostNoKey,
        Rows::FolderRotate,
        Rows::FolderInstall,
        Rows::TreeEmpty,
        Rows::SftpRow,
        Rows::SftpFileRow,
        Rows::SftpEmpty,
        Rows::Tab,
        Rows::Split,
    ] {
        let items = rows.items();
        let twice = twice_within(items, |item| item.action);
        assert!(
            twice.is_empty(),
            "the {rows:?} context menu offers one command twice: {:?}",
            twice
                .iter()
                .map(|&(i, j)| (items[i].label_key, items[j].label_key))
                .collect::<Vec<_>>()
        );
    }

    // (c) the Syntax highlighting submenu's six built-in names. A row there has
    // no action: choosing it selects **that** definition, so the row's identity
    // is its name, and two rows with one name would be one definition twice.
    let built = emuterra_ui::context_menu::built_in_items();
    let twice = twice_within(&built, |item| item.name);
    assert!(
        twice.is_empty(),
        "the Syntax highlighting submenu lists one name twice: {:?}",
        twice
            .iter()
            .map(|&(i, j)| (built[i].name, built[j].name))
            .collect::<Vec<_>>()
    );

    // ── the controls ────────────────────────────────────────────────────────
    let row = |key: &'static str, action| MenuBarEntry {
        label_key: key,
        chord: None,
        action,
        separator_before: false,
        mnemonic: None,
    };
    let twice_in_one = [
        row("menu-view.split-vertically", chrome::ChromeAction::ShowHelp),
        row(
            "menu-view.split-horizontally",
            chrome::ChromeAction::ShowHelp,
        ),
    ];
    assert_eq!(
        twice_within(&twice_in_one, |e| e.action),
        vec![(0, 1)],
        "two rows of one menu with the same action are a duplicate"
    );

    // Two **one-row** menus: each is clean, and the action they share is found
    // **across** them — which is the case the rule permits and the reason its
    // scope has to be a menu and not a list of rows.
    let help = [row("menu-help.help", chrome::ChromeAction::ShowHelp)];
    let view = [row(
        "menu-view.show-sidebar",
        chrome::ChromeAction::ShowHelp,
    )];
    assert_eq!(
        shared_between(&help, &view, |e| e.action),
        vec![(0, 0)],
        "the same action in two menus is not found across them, so the scope is not proved"
    );
    assert!(
        twice_within(&help, |e| e.action).is_empty()
            && twice_within(&view, |e| e.action).is_empty(),
        "a one-row menu cannot offer anything twice, and neither of these does"
    );

    // And the helper has no idea what a menu is: handed the two menus' rows as
    // **one** list it reports them. That is why every loop above hands it one
    // table, and not the ten context tables at once.
    let both = [help[0], view[0]];
    assert_eq!(
        twice_within(&both, |e| e.action),
        vec![(0, 1)],
        "the within-menu walk is comparing within its slice, not within a menu"
    );
}

/// The **tunnels** row was drawn disabled while it was not built.
///
/// The claim is the other half of the rule above: a row that says it is not
/// built and is not is a lie in the other direction.
#[test]
fn the_tunnels_row_is_built_now() {
    let tools = emuterra_ui::menu_bar::menu("Tools").expect("the Tools menu");
    let row = tools
        .entries
        .iter()
        .find(|e| e.label_key == "menu-tools.port-forwarding")
        .expect("the Tools menu holds Port forwarding…");
    assert_eq!(
        row.disabled_reason(),
        None,
        "the row is built: it opens the tunnels panel"
    );
    assert_eq!(
        row.action,
        chrome::ChromeAction::OpenTunnels,
        "and it opens the tunnels panel"
    );
}

/// The **parallel** row was drawn disabled while it was not built.
///
/// The claim is the other half of the rule above: a row that says it is not
/// built and is not is a lie in the other direction.
#[test]
fn the_parallel_row_is_built_now() {
    let tools = emuterra_ui::menu_bar::menu("Tools").expect("the Tools menu");
    let row = tools
        .entries
        .iter()
        .find(|e| e.label_key == "menu-tools.run-on-many-hosts")
        .expect("the Tools menu holds Run on many hosts…");
    assert_eq!(
        row.disabled_reason(),
        None,
        "the row is built: it opens the parallel dialog"
    );
    assert_eq!(
        row.action,
        chrome::ChromeAction::OpenParallel,
        "and it opens the parallel dialog"
    );
}

/// The two `Sessions` rows were drawn disabled while
/// they were not built.
///
/// The claim is the other half of the rule above: a row that says it is not
/// built and is not is a lie in the other direction.
#[test]
fn the_two_sessions_rows_are_built_now() {
    let sessions = emuterra_ui::menu_bar::menu("Sessions").expect("the Sessions menu");
    for (label, key) in [
        ("Manage hosts…", "menu-sessions.manage-hosts"),
        (
            "Import from SSH config…",
            "menu-sessions.import-from-ssh-config",
        ),
    ] {
        let row = sessions
            .entries
            .iter()
            .find(|e| e.label_key == key)
            .unwrap_or_else(|| panic!("the Sessions menu holds {label}"));
        assert_eq!(
            row.disabled_reason(),
            None,
            "{label} is built: it opens a window"
        );
    }
}

/// The **drawing** of a row that **works**.
///
/// The claim is the other half of the rule above: a row that says it is not
/// built and is not is a lie in the other direction. The `Macros` menu's
/// *Record a macro…* is drawn in the **ordinary** role, and **no phase** is
/// drawn beside it: the row works, and a row that works does not carry a
/// promise about a release that would build it.
#[test]
fn a_row_that_works_is_drawn_as_a_working_row() {
    let cfg = chrome::ChromeConfig::from_settings(&settings());
    let l = chrome::layout(SIZE, &cfg);
    let font =
        emuterra_termgpu::atlas::load_font(include_bytes!("../../../assets/fonts/mono-test.ttf"))
            .expect("the bundled font loads");
    let b = emuterra_ui::app::Bindings::from_settings(&settings()).expect("the bindings parse");
    let open = emuterra_ui::menu_bar::OpenMenu::open(
        "Macros",
        (10.0, l.menu_bar.y + l.menu_bar.h),
        &b,
        &emuterra_ui::menu_bar::MenuBarState::default(),
    )
    .expect("the Macros menu");
    let menu: Vec<String> = chrome::MENU_ITEMS
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    let toolbar: Vec<emuterra_ui::chrome::ToolbarButton> = chrome::toolbar_buttons();
    // The pointer is **on** the row, so the lit-up role is the one a working
    // control is drawn in.
    let state = a_state(&open, &menu, &toolbar, Some(Hit::MenuRow(0)));
    let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
    let painted = chrome::paint(
        &font,
        &mut emuterra_ui::icons::no_icons(),
        &l,
        &cfg,
        &state,
        &map,
    );

    let row = painted
        .labels
        .iter()
        .find(|l| l.text == "Record macro…")
        .expect("the row is drawn");
    assert_eq!(
        row.color, cfg.text_primary,
        "a row that works is drawn in the ordinary role"
    );
    // And **no phase** is drawn beside it: a row that works carries no
    // promise about the release that would build it.
    assert!(
        !painted.labels.iter().any(|l| l.text.contains("phase 7")),
        "a row that works names no phase: {:?}",
        painted
            .labels
            .iter()
            .map(|l| l.text.clone())
            .collect::<Vec<_>>()
    );
}

/// The `View` menu holds a **checked** *Show sidebar*, and the check follows the
/// window.
///
/// A check that is always drawn, or never drawn, is a decoration; the claim is that
/// it tracks the sidebar.
#[test]
fn the_view_menu_holds_a_checked_show_sidebar_that_follows_the_window() {
    let mut app = an_app();
    assert!(!app.sidebar_is_collapsed(), "the sidebar starts open");

    app.run_chrome_action(ChromeSource::Menu, "View");
    let rows = app.open_menu_rows();
    let row = rows
        .iter()
        .find(|r| r.label == "Show sidebar")
        .expect("the View menu holds Show sidebar");
    assert!(
        row.checked,
        "the sidebar is on screen, so the row is ticked"
    );

    // Collapse it, and the row follows.
    app.toggle_sidebar();
    assert!(app.sidebar_is_collapsed(), "the sidebar is gone");
    app.run_chrome_action(ChromeSource::Menu, "View");
    let rows = app.open_menu_rows();
    let row = rows
        .iter()
        .find(|r| r.label == "Show sidebar")
        .expect("the View menu holds Show sidebar");
    assert!(
        !row.checked,
        "the sidebar is gone, so the row is not ticked"
    );
}

/// Choosing *Show sidebar* collapses the sidebar and brings it back — through the
/// **same** function the double click on the edge uses.
///
/// The claim is not "the sidebar collapses" but "it collapses the way the double
/// click collapses it": both go through [`emuterra_ui::splitter::toggle_collapse`],
/// so "collapsed" is one rule in one place. The test names that function and the
/// rule it implements.
#[test]
fn choosing_show_sidebar_collapses_and_restores_through_toggle_collapse() {
    let mut app = an_app();
    let width = app.sidebar_restore_width();

    app.run_chrome_action(ChromeSource::Menu, "View");
    let rows = app.open_menu_rows();
    let row = rows
        .iter()
        .position(|r| r.label == "Show sidebar")
        .expect("the View menu holds Show sidebar");
    assert!(app.choose_menu_bar_row(row));
    assert!(app.sidebar_is_collapsed(), "the sidebar collapsed");

    // The width that comes back is the one the rule remembers — the same answer
    // `splitter::toggle_collapse` gives.
    let (collapsed, remembered) = emuterra_ui::splitter::toggle_collapse(false, width, width);
    assert!(collapsed, "the rule collapses");
    assert_eq!(remembered, width, "and remembers the width it closed");

    app.run_chrome_action(ChromeSource::Menu, "View");
    let rows = app.open_menu_rows();
    let row = rows
        .iter()
        .position(|r| r.label == "Show sidebar")
        .expect("the View menu holds Show sidebar");
    assert!(app.choose_menu_bar_row(row));
    assert!(!app.sidebar_is_collapsed(), "and it came back");
}

/// The **key** does the same as the menu row.
///
/// One rule, two doors: the chord and the menu item both end in the window's own
/// `toggle_sidebar`, so they cannot disagree about what "collapsed" means.
#[test]
fn the_sidebar_toggle_key_does_what_the_menu_row_does() {
    let mut app = an_app();
    let key = chord("J", true, true); // `ctrl+shift+j`
    assert!(
        matches!(
            app.press(key),
            Some(emuterra_ui::app::Action::ToggleSidebar)
        ),
        "the sidebar's chord is the window's own action"
    );
    app.apply(emuterra_ui::app::Action::ToggleSidebar);
    assert!(app.sidebar_is_collapsed(), "and it collapsed the sidebar");

    // And the **menu** prints the same chord — this person's one, read out of the
    // bindings and not out of the schema's default.
    app.run_chrome_action(ChromeSource::Menu, "View");
    let rows = app.open_menu_rows();
    let row = rows
        .iter()
        .find(|r| r.label == "Show sidebar")
        .expect("the View menu holds Show sidebar");
    assert_eq!(
        row.hint.as_deref(),
        Some("Ctrl+Shift+J"),
        "the row prints the chord, and the chord is the one that works"
    );
}

/// `Esc` closes the menu.
#[test]
fn escape_closes_the_menu() {
    let mut app = an_app();
    app.run_chrome_action(ChromeSource::Menu, "View");
    assert!(app.menu_bar_is_open());
    assert!(app.menu_bar_key(named(winit::keyboard::NamedKey::Escape)));
    assert!(!app.menu_bar_is_open(), "Esc closed it");
}

/// And a key the menu does **not** own closes it **and is consumed**.
///
/// The context menu's rule, and the same reason: a chord printed beside a row must
/// not do something else while the panel is showing. The "consumed" half is the
/// point: the key must not reach the shell either.
#[test]
fn a_key_the_menu_does_not_own_closes_it_and_is_consumed() {
    let mut app = an_app();
    app.run_chrome_action(ChromeSource::Menu, "View");
    assert!(app.menu_bar_is_open());
    // A key the menu does not own.
    assert!(app.menu_bar_key(chord("Q", true, false)));
    assert!(!app.menu_bar_is_open(), "the menu closed");
    assert!(
        app.note().contains("menu closed"),
        "and it said so: {:?}",
        app.note()
    );
}

/// The menu takes the keyboard **before** the window's own bindings.
///
/// This is the claim that keeps a printed chord honest: while the panel is showing,
/// `Ctrl+Q` closes the panel and **not** the window.
#[test]
fn the_menu_takes_the_key_before_the_window_s_own_bindings() {
    let mut app = an_app();
    app.run_chrome_action(ChromeSource::Menu, "View");
    assert!(app.menu_bar_is_open());
    // `Ctrl+Q` is the window's quit key.
    assert!(app.menu_bar_key(chord("Q", true, false)));
    assert!(!app.menu_bar_is_open(), "the menu closed");
    assert!(
        !app.window_should_close(),
        "and the window did not: the key belonged to the menu"
    );
}

/// The sidebar's edge has a **tooltip**, and it waits for its delay.
///
/// The text is the claim: "drag to resize · double-click to hide" — the two gestures
/// that work, and nothing else.
#[test]
fn the_sidebar_edge_has_a_tooltip_that_waits_for_its_delay() {
    let mut app = an_app().with_tooltip_delay_ms(500);
    assert_eq!(
        emuterra_ui::menu_bar::sidebar_edge_tooltip(),
        "drag to resize · double-click to hide"
    );
    // The pointer has to be **on the edge**. The edge's x is the sidebar's right
    // edge, and the hit zone is `ui.splitter_hit_px` wide around it.
    app.refresh_hits(SIZE);
    let map = app.hit_map();
    let splitter = map
        .splitter
        .expect("the window has a sidebar, so it has an edge");
    let x = splitter.band.x + splitter.band.w * 0.5;
    let y = splitter.band.y + splitter.band.h * 0.5;
    app.on_pointer_moved(x, y);
    assert!(
        !app.tooltip_due(),
        "the pointer has just arrived: the tooltip waits for its delay"
    );
    // And the delay is a **setting**, so the rule is a function of it and not a
    // constant in the window.
    assert!(!emuterra_ui::menu_bar::tooltip_due(
        Some(std::time::Instant::now()),
        std::time::Instant::now() + std::time::Duration::from_millis(499),
        500
    ));
    assert!(emuterra_ui::menu_bar::tooltip_due(
        Some(std::time::Instant::now()),
        std::time::Instant::now() + std::time::Duration::from_millis(500),
        500
    ));
}

/// The menu's rows are **hit-able**: the panel that is drawn is the panel that is
/// clicked.
///
/// The rows come from the same `menu_layout` the painter calls, so this is really a
/// claim about one function — but it is the claim a person makes when a click does
/// nothing, and it is cheap to make.
#[test]
fn the_open_menus_rows_are_in_the_hit_map() {
    let mut app = an_app();
    app.run_chrome_action(ChromeSource::Menu, "View");
    // The map is built from the frame's own state, so it needs a frame with the
    // menu open in it.
    app.refresh_hits(SIZE);
    let map = app.hit_map();
    assert!(
        !map.menu_rows.is_empty(),
        "the open menu has no rows in the hit map: a menu that is drawn and cannot be \\
         clicked looks broken in a way nobody can report precisely"
    );
    // And the row's band is where the panel is: clicking its centre finds it.
    let spot = map.menu_rows[0];
    let hit = map.hit_test(
        spot.band.x + spot.band.w * 0.5,
        spot.band.y + spot.band.h * 0.5,
    );
    assert_eq!(hit, Hit::MenuRow(0), "the first row is where it is drawn");
}

/// A click on a **row** of the open drop-down **runs that row**.
///
/// *"Clicks on menu items don't work — they don't select the item"*. The rows were
/// proved to be **in the hit map** (the test above), but nothing proved that a
/// click on one **runs** it — and the two are different claims: a map can hold the
/// row and the click can still be answered by something else.
///
/// The claim is about the **window's own state**: *View → Show sidebar* is a
/// toggle, so the sidebar's own flag is what says the row ran.
#[test]
fn a_click_on_a_row_of_the_open_menu_runs_that_row() {
    let mut app = an_app_with_a_frame();
    app.run_chrome_action(ChromeSource::Menu, "View");
    // The map is built from the frame's own state, so the rows need a frame with
    // the menu open in it.
    app.refresh_hits(SIZE);
    let map = app.hit_map();
    let spot = map
        .menu_rows
        .iter()
        .find(|s| matches!(s.hit, Hit::MenuRow(0)))
        .expect("the first row is in the map");
    let at = (
        spot.band.x + spot.band.w * 0.5,
        spot.band.y + spot.band.h * 0.5,
    );
    let was = app.sidebar_is_collapsed();

    assert!(app.menu_click(at), "the click was consumed by the menu");
    assert!(!app.menu_bar_is_open(), "the menu closed: {:?}", app.note());
    assert_ne!(
        app.sidebar_is_collapsed(),
        was,
        "the row's action did not run: the click closed the menu and did nothing else \
         (note: {:?})",
        app.note()
    );
}

/// The **toolbar**'s *View* opens the **same View menu** as the menu bar's.
///
/// The two bars share five labels, and this is the half that says the toolbar is
/// still the toolbar — and, that both *View* controls are the menu's door (the
/// scrollback's clear is a **row** of that menu, proved in `chrome_actions.rs`).
#[test]
fn the_toolbar_is_unchanged_by_the_menu_bar_growing() {
    let mut app = an_app();
    let view = chrome::TOOLBAR_ITEMS
        .iter()
        .position(|l| *l == "toolbar.view")
        .expect("the toolbar has a View button");
    assert!(matches!(
        chrome::chrome_action(ChromeSource::Toolbar, "toolbar.view"),
        Some(chrome::ChromeAction::OpenMenu)
    ));
    // And the menu bar's `View` opens the **same** menu.
    assert!(matches!(
        chrome::chrome_action(ChromeSource::Menu, "View"),
        Some(chrome::ChromeAction::OpenMenu)
    ));
    assert!(app.run_chrome_action(ChromeSource::Toolbar, "toolbar.view"));
    assert!(
        app.menu_bar_is_open(),
        "the toolbar's View opens the View menu"
    );
    let rows = app.open_menu_rows();
    assert!(
        rows.iter().any(|r| r.label == "Show sidebar"),
        "the menu is the View menu: {rows:?}"
    );
    let _ = view;
}

/// The centre of a menu-bar **label**, in window pixels.
///
/// The hit map's own answer, because the map is where the label was drawn: a point
/// worked out from the chrome's arithmetic would be a second arithmetic, and a
/// second arithmetic is how a test ends up clicking a place nothing is.
fn label_centre(map: &chrome::HitMap, label: &str) -> (f32, f32) {
    let i = chrome::MENU_ITEMS
        .iter()
        .position(|l| *l == label)
        .unwrap_or_else(|| panic!("the bar has a {label} label"));
    let spot = map
        .menu
        .iter()
        .find(|s| s.hit == Hit::MenuItem(i))
        .unwrap_or_else(|| panic!("the {label} label is in the hit map"));
    (
        spot.band.x + spot.band.w * 0.5,
        spot.band.y + spot.band.h * 0.5,
    )
}

/// An app with a **frame** behind it, so the bar's labels are where they are drawn.
///
/// The drop-down opens **under its own label**, and the label's place comes from the
/// frame's hit map: a window that has never drawn a frame has no hit map, and the
/// menu would open at the origin — which is a place nothing is.
fn an_app_with_a_frame() -> TerminalApp {
    let mut app = an_app();
    app.refresh_hits(SIZE);
    app
}

/// A click on **another** menu-bar label opens **that** menu.
#[test]
fn a_click_on_another_label_switches_the_open_menu() {
    let mut app = an_app_with_a_frame();
    app.run_chrome_action(ChromeSource::Menu, "View");
    assert_eq!(app.open_menu_label(), Some("View"));

    app.refresh_hits(SIZE);
    let map = app.hit_map();
    let at = label_centre(&map, "Tools");
    assert!(app.menu_click(at), "the click was consumed by the menu");
    assert_eq!(
        app.open_menu_label(),
        Some("Tools"),
        "the click on the Tools label did not open the Tools menu"
    );
    // And the menu is **still open** — a switch is not a close.
    assert!(app.menu_bar_is_open());
}

/// A click on the **same** label closes the menu.
///
/// The other half of the rule above, and the one a person expects: the label of the
/// menu that is showing is a **toggle**, like every other menu bar in every other
/// program.
#[test]
fn a_click_on_the_same_label_closes_the_menu() {
    let mut app = an_app_with_a_frame();
    app.run_chrome_action(ChromeSource::Menu, "View");
    app.refresh_hits(SIZE);
    let map = app.hit_map();
    let at = label_centre(&map, "View");
    assert!(app.menu_click(at), "the click was consumed by the menu");
    assert!(
        !app.menu_bar_is_open(),
        "the click on the open menu's own label did not close it"
    );
}

/// And a click **anywhere else** still closes it and does nothing else.
///
/// The rule the switch did not change: the person aimed at a menu, and the menu is
/// what the click was for.
#[test]
fn a_click_away_from_the_bar_closes_the_menu_and_does_nothing_else() {
    let mut app = an_app_with_a_frame();
    app.run_chrome_action(ChromeSource::Menu, "View");
    app.refresh_hits(SIZE);
    assert!(app.menu_click((700.0, 700.0)), "the click was consumed");
    assert!(!app.menu_bar_is_open(), "the menu closed");
    assert!(
        app.note().contains("menu closed"),
        "and it said so: {:?}",
        app.note()
    );
}

/// The **pointer** switching: hovering another label switches the open menu.
#[test]
fn hovering_another_label_switches_the_open_menu() {
    let mut app = an_app_with_a_frame();
    app.run_chrome_action(ChromeSource::Menu, "View");
    app.refresh_hits(SIZE);
    let map = app.hit_map();
    let (x, y) = label_centre(&map, "Tools");
    app.on_pointer_moved(x, y);
    assert_eq!(
        app.open_menu_label(),
        Some("Tools"),
        "the pointer moved onto the Tools label and the menu did not follow"
    );
}

/// The pointer resting on the **open** menu's own label leaves it alone.
///
/// The other half: re-opening the menu would throw away the row the keyboard had
/// moved to, for a pointer that has not moved off the label at all.
#[test]
fn hovering_the_open_label_leaves_the_menu_alone() {
    let mut app = an_app_with_a_frame();
    app.run_chrome_action(ChromeSource::Menu, "View");
    // The keyboard moves the highlight to the first row.
    app.menu_bar_key(named(winit::keyboard::NamedKey::ArrowDown));
    app.refresh_hits(SIZE);
    let map = app.hit_map();
    let (x, y) = label_centre(&map, "View");
    app.on_pointer_moved(x, y);
    assert_eq!(app.open_menu_label(), Some("View"));
    // And the highlight the keyboard moved to is still where it was: `Enter`
    // chooses the **first** row, and the sidebar is what that row does. A menu
    // that had been opened again would have had nothing highlighted, and `Enter`
    // would have closed it and done nothing.
    assert!(app.menu_bar_key(named(winit::keyboard::NamedKey::Enter)));
    assert!(
        app.sidebar_is_collapsed(),
        "the highlighted row was not the one that was chosen"
    );
}

/// `Left` and `Right` move along the **bar**.
///
/// The keyboard's rule, the way every program with a menu bar has it: the menu that
/// is open is replaced by the one next to it, and the menu stays open.
#[test]
fn left_and_right_move_to_the_neighbouring_menu() {
    let mut app = an_app();
    app.run_chrome_action(ChromeSource::Menu, "View");
    assert_eq!(app.open_menu_label(), Some("View"));

    assert!(app.menu_bar_key(named(winit::keyboard::NamedKey::ArrowRight)));
    assert_eq!(
        app.open_menu_label(),
        Some("Tools"),
        "Right did not open the menu to the right"
    );
    assert!(app.menu_bar_is_open(), "the menu is still open");

    assert!(app.menu_bar_key(named(winit::keyboard::NamedKey::ArrowLeft)));
    assert_eq!(
        app.open_menu_label(),
        Some("View"),
        "Left did not go back to the menu on the left"
    );
    assert!(app.menu_bar_is_open(), "and it is still open");
}

/// At the **end** of the bar there is nowhere to go, and the menu **stays** open.
///
/// The key is still **consumed** — a key the open menu does not own must not reach
/// the shell underneath it — and a bar that wrapped round would put `Help` next to
/// `Terminal`.
#[test]
fn right_at_the_end_of_the_bar_does_nothing_and_keeps_the_menu_open() {
    let mut app = an_app();
    app.run_chrome_action(ChromeSource::Menu, "Help");
    assert!(app.menu_bar_key(named(winit::keyboard::NamedKey::ArrowRight)));
    assert_eq!(
        app.open_menu_label(),
        Some("Help"),
        "Right at the end of the bar moved the menu"
    );
    assert!(app.menu_bar_is_open(), "and the menu is still open");
}

/// `Enter` chooses the **highlighted** row.
///
/// The claim is made through the **window's own state**: the sidebar is what the
/// `View` menu's first row does, and choosing it collapses the sidebar.
#[test]
fn enter_chooses_the_highlighted_row() {
    let mut app = an_app_with_a_frame();
    app.run_chrome_action(ChromeSource::Menu, "View");
    // The keyboard moves the highlight to the first row.
    app.menu_bar_key(named(winit::keyboard::NamedKey::ArrowDown));
    assert!(app.menu_bar_key(named(winit::keyboard::NamedKey::Enter)));
    assert!(
        app.sidebar_is_collapsed(),
        "Enter did not choose the highlighted row: {:?}",
        app.note()
    );
    assert!(!app.menu_bar_is_open(), "and the menu closed");
}

/// The **neighbour** is the bar's own order, and there is none at the ends.
///
/// The rule the keyboard asks, asked directly: the neighbour of `View` is `Tools`
/// and the neighbour of `Terminal` is `Sessions`, and `Terminal` has **no** neighbour
/// to the left.
#[test]
fn the_neighbour_is_the_bar_s_own_order() {
    assert_eq!(
        emuterra_ui::menu_bar::neighbour("View", 1),
        Some("Tools"),
        "the menu to the right of View"
    );
    assert_eq!(
        emuterra_ui::menu_bar::neighbour("View", -1),
        Some("Sessions"),
        "the menu to the left of View"
    );
    assert_eq!(
        emuterra_ui::menu_bar::neighbour("Terminal", -1),
        None,
        "the first menu has no menu to its left"
    );
    assert_eq!(
        emuterra_ui::menu_bar::neighbour("Help", 1),
        None,
        "the last menu has no menu to its right"
    );
    assert_eq!(
        emuterra_ui::menu_bar::neighbour("Nothing", 1),
        None,
        "a label that is not on the bar has no neighbour"
    );
}

/// The **click decides**: the pointer's arrival opens a menu, and the click that
/// follows does **not** close it.
///
/// The sequence a real mouse makes is *arrive, then press* — and the old tests
/// never ran it: they called `click_menu_bar_row` directly, with no pointer
/// movement before it.
///
/// What Windows does: the menu the pointer opened **stays** open on the first
/// click (that click is the person's first click *on that menu*), and the click
/// after it closes it.
#[test]
fn the_click_after_the_pointers_arrival_keeps_the_menu_open() {
    let mut app = an_app_with_a_frame();
    app.run_chrome_action(ChromeSource::Menu, "View");
    app.refresh_hits(SIZE);
    let map = app.hit_map();
    let (x, y) = label_centre(&map, "Tools");

    // The pointer arrives on the **Tools** label: the menu follows it.
    app.on_pointer_moved(x, y);
    assert_eq!(
        app.open_menu_label(),
        Some("Tools"),
        "the pointer moved onto the Tools label and the menu did not follow"
    );

    // The **click** that follows — the same label, and the menu **stays** open.
    assert!(
        app.menu_click((x, y)),
        "the click was not consumed by the open menu"
    );
    assert_eq!(
        app.open_menu_label(),
        Some("Tools"),
        "the click closed the menu the pointer had opened (note: {:?})",
        app.note()
    );

    // And the click **after** that one closes it, which is what a person expects
    // from a menu that is open under the pointer.
    assert!(
        app.menu_click((x, y)),
        "the click was not consumed by the open menu"
    );
    assert!(
        !app.menu_bar_is_open(),
        "the second click did not close the menu (note: {:?})",
        app.note()
    );
}

/// The **control**: a menu a **click** opened closes on the next click.
///
/// The other half of the rule above, and the reason the fix is not "the menu
/// never closes on a click": the pointer did not move, so the menu was opened by
/// the click, and the click on the same label closes it — the rule as it was
/// before the wave.
#[test]
fn a_menu_a_click_opened_closes_on_the_next_click() {
    let mut app = an_app_with_a_frame();
    app.run_chrome_action(ChromeSource::Menu, "View");
    app.refresh_hits(SIZE);
    let map = app.hit_map();
    let (x, y) = label_centre(&map, "View");

    // The click on the **same** label, with no pointer movement in between.
    assert!(
        app.menu_click((x, y)),
        "the click was not consumed by the open menu"
    );
    assert!(
        !app.menu_bar_is_open(),
        "a menu a click opened did not close on the next click (note: {:?})",
        app.note()
    );
}

/// A **disabled row still names its phase**.
///
/// The column holds this person's chord for a row that works, and the reason a
/// row cannot be pressed for one that does not. Both are drawn muted, and the
/// row is still **drawn and hit**: a person has to be able to find the row to
/// read when it arrives.
#[test]
fn a_disabled_row_still_names_its_phase() {
    let settings = settings();
    let cfg = chrome::ChromeConfig::from_settings(&settings);
    let l = chrome::layout(SIZE, &cfg);
    let font =
        emuterra_termgpu::atlas::load_font(include_bytes!("../../../assets/fonts/mono-test.ttf"))
            .expect("the bundled font loads");
    let phase = "phase 99 builds it";
    let open = emuterra_ui::menu_bar::OpenMenu {
        label: "Tools",
        at: (10.0, l.menu_bar.y + l.menu_bar.h),
        selected: None,
        rows: vec![
            emuterra_ui::menu_bar::MenuBarRow {
                label: "Generate key…".to_string(),
                hint: None,
                action: chrome::ChromeAction::GenerateKey,
                checked: false,
                separator_before: false,
                mnemonic: None,
                mnemonic_byte: None,
            },
            emuterra_ui::menu_bar::MenuBarRow {
                label: "QoS…".to_string(),
                hint: Some(phase.to_string()),
                action: chrome::ChromeAction::NotBuilt(phase),
                checked: false,
                separator_before: true,
                mnemonic: None,
                mnemonic_byte: None,
            },
        ],
    };
    let menu: Vec<String> = chrome::MENU_ITEMS
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    let toolbar: Vec<emuterra_ui::chrome::ToolbarButton> = chrome::toolbar_buttons();
    let state = a_state(&open, &menu, &toolbar, None);
    let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
    let painted = chrome::paint(
        &font,
        &mut emuterra_ui::icons::no_icons(),
        &l,
        &cfg,
        &state,
        &map,
    );

    let label = painted
        .labels
        .iter()
        .find(|lab| lab.text == "QoS…")
        .expect("the disabled row is drawn");
    assert_eq!(
        label.color, cfg.text_muted,
        "a row that cannot be pressed is not drawn muted"
    );
    let hint = painted
        .labels
        .iter()
        .find(|lab| lab.text == phase)
        .expect("the disabled row names no reason for its state");
    assert_eq!(
        hint.color, cfg.text_muted,
        "the reason is drawn as loudly as a chord that works"
    );
    assert!(
        hint.x > label.x,
        "the reason is not in the right-hand column: it starts at {} and the label at {}",
        hint.x,
        label.x
    );
    // And the row is still a **target**: a person can find it, and pressing it
    // is what makes the window say why it did nothing.
    let spot = map
        .menu_rows
        .iter()
        .find(|s| s.hit == Hit::MenuRow(1))
        .expect("the disabled row is not in the hit map");
    assert_eq!(
        map.hit_test(
            spot.band.x + spot.band.w * 0.5,
            spot.band.y + spot.band.h * 0.5
        ),
        Hit::MenuRow(1),
        "the disabled row is drawn at one place and clicked at another"
    );
}

/// The mnemonic's underline is drawn **only** while `Alt` is held, and it sits
/// where the letter is: one pixel under the glyph, at the glyph's measured place.
///
/// ## Why `Tools` and not `Terminal`
///
/// `Tools` answers to its **second** letter. A painter that put the line at the
/// label's left edge, or at "the first letter", would pass on `Terminal`, `View`
/// or `Help` and be wrong here — so the claim is made on the one label where a
/// constant offset and the measured position differ by a glyph.
///
/// ## The measured answer
///
/// The underline's `x` is the label's own `x` plus the face's advance over the
/// prefix `T`, its `y` is the label's line top plus the face's `ascent` plus the
/// one pixel, its `w` is the advance of `o`, and its height is that one pixel.
/// The test asks the same [`chrome::Measurer`] the painter asks and not a copy of
/// the arithmetic.
#[test]
fn the_underline_is_drawn_only_while_alt_is_held() {
    let cfg = chrome::ChromeConfig::from_settings(&settings());
    let l = chrome::layout(SIZE, &cfg);
    let font =
        emuterra_termgpu::atlas::load_font(include_bytes!("../../../assets/fonts/mono-test.ttf"))
            .expect("the bundled font loads");
    let b = emuterra_ui::app::Bindings::from_settings(&settings()).expect("the bindings parse");
    let open = emuterra_ui::menu_bar::OpenMenu::open(
        "Terminal",
        (10.0, l.menu_bar.y + l.menu_bar.h),
        &b,
        &emuterra_ui::menu_bar::MenuBarState::default(),
    )
    .expect("the Terminal menu");
    let menu: Vec<String> = chrome::MENU_ITEMS
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    let toolbar: Vec<emuterra_ui::chrome::ToolbarButton> = chrome::toolbar_buttons();
    let m = chrome::Measurer::new(&font, cfg.font_px);

    let painted = |alt_held: bool| {
        let state = a_state_with_alt(&open, &menu, &toolbar, None, alt_held);
        let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
        chrome::paint(
            &font,
            &mut emuterra_ui::icons::no_icons(),
            &l,
            &cfg,
            &state,
            &map,
        )
    };

    // `Alt` up: the bar is the ordinary bar, and no hairline stands under the
    // Tools letter.
    let without = painted(false);
    let tools = without
        .labels
        .iter()
        .find(|label| label.text == "Tools")
        .expect("the bar draws Tools");
    let in_the_bar = |r: &&emuterra_termgpu::pipeline::Rect| {
        r.y >= l.menu_bar.y && r.y + r.h <= l.menu_bar.y + l.menu_bar.h
    };
    assert!(
        !without
            .rects
            .iter()
            .filter(in_the_bar)
            .any(|r| r.x >= tools.x - 0.01 && r.x <= tools.x + m.width("Tools")),
        "the bar drew a mnemonic underline with Alt up"
    );

    // `Alt` down: one hairline, under the `o`.
    let with = painted(true);
    let tools = with
        .labels
        .iter()
        .find(|label| label.text == "Tools")
        .expect("the bar draws Tools");
    let mnemonic = emuterra_ui::menu_bar::mnemonic_of("Tools").expect("Tools has a mnemonic");
    let byte = "Tools"
        .find(mnemonic)
        .expect("the label carries its mnemonic");
    let glyph = &"Tools"[byte..byte + mnemonic.len_utf8()];
    let expected_x = tools.x + m.width(&"Tools"[..byte]);
    let expected_y = tools.y + m.ascent() + 1.0;
    let expected_w = m.width(glyph);
    let under: Vec<_> = with
        .rects
        .iter()
        .filter(in_the_bar)
        .filter(|r| (r.x - expected_x).abs() < 0.01)
        .collect();
    assert_eq!(
        under.len(),
        1,
        "one hairline under the Tools mnemonic, found {}",
        under.len()
    );
    let line = under[0];
    assert_eq!(
        (line.y, line.h),
        (expected_y, 1.0),
        "the underline is not one pixel below the baseline"
    );
    assert_eq!(
        line.w, expected_w,
        "the underline is not as wide as the glyph it marks"
    );

    // And it is **not** at a constant offset: `Tools` answers to its second
    // letter, so the line starts a glyph in and not at the label's edge.
    assert!(
        line.x > tools.x + 1.0,
        "the underline sat at the label's edge, which is the first letter and not `o`: \
         x = {}, label = {}",
        line.x,
        tools.x
    );
}

/// `Alt` + the menu's letter opens that menu, and the same letter **without**
/// `Alt` is the shell's text.
///
/// The two halves are one claim: a mnemonic path that also took the bare letter
/// would make `o` untypable, and one that took only the bare letter would be a
/// menu bar a keyboard cannot reach.
#[test]
fn alt_and_the_letter_open_the_menu() {
    fn alt_char(c: char) -> emuterra_termcore::Key {
        let mut mods = winit::keyboard::ModifiersState::empty();
        mods.insert(winit::keyboard::ModifiersState::ALT);
        emuterra_ui::app::key_from(winit::keyboard::Key::Character(c.to_string().into()), mods)
    }

    for (letter, label) in [
        ('T', "Terminal"),
        ('S', "Sessions"),
        ('V', "View"),
        ('o', "Tools"),
        ('e', "Settings"),
        ('M', "Macros"),
        ('H', "Help"),
    ] {
        let mut app = an_app();
        assert!(
            app.press(alt_char(letter)).is_none(),
            "Alt+{letter} became an action instead of the menu bar's"
        );
        assert_eq!(
            app.open_menu_label(),
            Some(label),
            "Alt+{letter} did not open {label}"
        );
        assert!(app.menu_bar_is_open(), "and the menu is open");
    }

    // The same gesture in the other case: the stored letters are `T` and `o`,
    // and the character winit reports depends on the layout and `Shift`, so
    // `Alt+t` and `Alt+Shift+O` must open the same menus.
    let mut app = an_app();
    assert!(app.press(alt_char('t')).is_none());
    assert_eq!(
        app.open_menu_label(),
        Some("Terminal"),
        "lower-case `Alt+t` did not open Terminal"
    );
    let mut app = an_app();
    assert!(app.press(alt_char('O')).is_none());
    assert_eq!(
        app.open_menu_label(),
        Some("Tools"),
        "`Alt+Shift+O` did not open Tools"
    );

    // A **bare** letter is the shell's, and no menu opens.
    let mut app = an_app();
    match app.press(chord("o", false, false)) {
        Some(emuterra_ui::app::Action::Write(bytes)) => {
            assert_eq!(bytes, b"o", "the bare letter is the shell's `o`");
        }
        other => panic!("a bare `o` did not reach the shell: {other:?}"),
    }
    assert!(!app.menu_bar_is_open(), "a bare letter opened a menu");

    // The **tab strip** owns four keys and not a letter, so the bar still
    // answers from it — a mnemonic a person could not use while the strip had
    // the keyboard would be a menu bar that stopped existing in one focus state.
    let mut app = an_app();
    assert!(app.focus_region(1), "Terminal → Tree");
    assert!(app.focus_region(1), "Tree → Tabs");
    assert!(app.press(alt_char('V')).is_none());
    assert_eq!(app.open_menu_label(), Some("View"));

    // **Ctrl+Alt** is refused: on layouts that put `AltGr` there it produces a
    // character (`@`, `{`, `€`), and a window that took it would make the
    // character untypable.
    let mut app = an_app();
    let mut mods = winit::keyboard::ModifiersState::empty();
    mods.insert(winit::keyboard::ModifiersState::ALT);
    mods.insert(winit::keyboard::ModifiersState::CONTROL);
    let alt_gr = emuterra_ui::app::key_from(winit::keyboard::Key::Character("e".into()), mods);
    assert!(
        matches!(app.press(alt_gr), Some(emuterra_ui::app::Action::Write(_))),
        "Ctrl+Alt+E was taken by the menu bar instead of reaching the shell"
    );
    assert!(!app.menu_bar_is_open());

    // And a mnemonic pressed while a menu is **open** switches to its menu, the
    // way every desktop menu bar does.
    let mut app = an_app();
    app.run_chrome_action(ChromeSource::Menu, "Tools");
    assert!(app.menu_bar_key(alt_char('e')), "the mnemonic was consumed");
    assert_eq!(
        app.open_menu_label(),
        Some("Settings"),
        "Alt+e did not switch the open menu to Settings"
    );
}

/// The modifier event asks for a frame **when it changes**, and only then.
///
/// The underline is the reason: it is drawn from the window's modifier state, and
/// an idle window with `terminal.cursor_blink = false` draws no frames at all —
/// so pressing or releasing `Alt` has to be its own reason for a frame, or the
/// underline appears late and stays painted after the key is up. The counter is
/// the window's own [`TerminalApp::redraw_requests`], the same one
/// `tests/input_damage.rs` asks.
#[test]
fn alt_changing_asks_for_a_frame_and_a_repeat_does_not() {
    use winit::keyboard::ModifiersState;

    let mut app = an_app();
    let before = app.redraw_requests();
    assert!(
        app.mods_changed(ModifiersState::ALT),
        "pressing Alt is a change"
    );
    assert_eq!(
        app.redraw_requests(),
        before + 1,
        "pressing Alt did not ask for a frame, so the underline waits for unrelated damage"
    );
    assert!(
        !app.mods_changed(ModifiersState::ALT),
        "the same state is not a change"
    );
    assert_eq!(
        app.redraw_requests(),
        before + 1,
        "a repeated ModifiersChanged asked for a frame"
    );
    assert!(
        app.mods_changed(ModifiersState::empty()),
        "releasing Alt is a change"
    );
    assert_eq!(
        app.redraw_requests(),
        before + 2,
        "releasing Alt did not ask for a frame, so the underline stays painted"
    );

    // `Super` is the meta key `key_from` calls Alt, and the painter's own
    // predicate must agree: one `Alt`/meta rule, not two spellings.
    let mut app = an_app();
    assert!(app.mods_changed(ModifiersState::SUPER));
    assert!(
        app.alt_is_held(),
        "Super did not make the painter's `alt_held` true"
    );
    let key = emuterra_ui::app::key_from(
        winit::keyboard::Key::Character("t".into()),
        ModifiersState::SUPER,
    );
    assert!(key.alt, "Super did not make the keyboard's `Key::alt` true");
    assert!(app.press(key).is_none());
    assert_eq!(
        app.open_menu_label(),
        Some("Terminal"),
        "Win+T did not open Terminal, though `key_from` calls Super Alt"
    );
}

/// One row of a made-up table: a label and whether a rule stands above it.
///
/// The action is the window's own *New local terminal*, because a rule count is a
/// fact about the **rules** and this table must not also be a claim about what a
/// row does.
const fn a_row(label: &'static str, separator_before: bool) -> emuterra_ui::menu_bar::MenuBarEntry {
    emuterra_ui::menu_bar::MenuBarEntry {
        label_key: label,
        chord: None,
        action: chrome::ChromeAction::NewLocalSession,
        separator_before,
        mnemonic: None,
    }
}

/// **A group of one row merges into its neighbour** — and the first and the last
/// group are never merged away.
///
/// The cases are the rule's halves, and each one is a table whose answer differs
/// if that half is missing:
///
/// * `A | B | C` — three groups of one — draws **one** rule, not two: the
///   *first* group is never merged into the second, so the middle group of one
///   is the one that joins its neighbour. Without that exemption the table would
///   draw no rule at all.
/// * `A | B C` — a first group of one — keeps its rule: the top of a menu is
///   where a person starts reading, and the rule under the first row is what
///   says the primary action ends here.
/// * `A B | C` — a trailing group of one — keeps its rule: the rule is what says
///   the list ends here.
/// * A rule on the **first row** is not a boundary at all: the panel's top edge
///   is not a group, and the layout has never drawn it.
#[test]
fn a_group_of_one_merges_into_its_neighbour() {
    use emuterra_ui::menu_bar::separators_in;

    // A, rule, B, rule, C: the middle group of one merges into the group below
    // it, so **one** rule survives instead of two.
    const THREE_GROUPS_OF_ONE: [emuterra_ui::menu_bar::MenuBarEntry; 3] =
        [a_row("A", false), a_row("B", true), a_row("C", true)];
    assert_eq!(
        separators_in(&THREE_GROUPS_OF_ONE),
        1,
        "three groups of one row draw one rule, not two"
    );

    // A | B C: the first group is one row and its rule stays.
    const FIRST_GROUP_OF_ONE: [emuterra_ui::menu_bar::MenuBarEntry; 3] =
        [a_row("A", false), a_row("B", true), a_row("C", false)];
    assert_eq!(
        separators_in(&FIRST_GROUP_OF_ONE),
        1,
        "the first group is never merged into the second"
    );

    // A B | C: the trailing group is one row and its rule stays.
    const TRAILING_GROUP_OF_ONE: [emuterra_ui::menu_bar::MenuBarEntry; 3] =
        [a_row("A", false), a_row("B", false), a_row("C", true)];
    assert_eq!(
        separators_in(&TRAILING_GROUP_OF_ONE),
        1,
        "a trailing group of one keeps its rule"
    );

    // A B | C D: two groups of two — nothing merges, and nothing is invented.
    const TWO_GROUPS_OF_TWO: [emuterra_ui::menu_bar::MenuBarEntry; 4] = [
        a_row("A", false),
        a_row("B", false),
        a_row("C", true),
        a_row("D", false),
    ];
    assert_eq!(separators_in(&TWO_GROUPS_OF_TWO), 1);

    // A rule on the **first row**: the panel's top edge is not a group, so the
    // row draws nothing — and the count agrees with the layout that has always
    // ignored it.
    const RULE_ON_ROW_ZERO: [emuterra_ui::menu_bar::MenuBarEntry; 2] =
        [a_row("A", true), a_row("B", false)];
    assert_eq!(
        separators_in(&RULE_ON_ROW_ZERO),
        0,
        "a rule above the first row is not a boundary"
    );

    // A table with no rule at all draws none.
    const ONE_GROUP: [emuterra_ui::menu_bar::MenuBarEntry; 2] =
        [a_row("A", false), a_row("B", false)];
    assert_eq!(separators_in(&ONE_GROUP), 0);
}

/// **The bar's groups, table by table**: the rule's answer for the rows the
/// window draws.
///
/// A group is named by the label of the row that **starts** it, and the rows are
/// in the table's order, so this list names every group of every menu exactly
/// once. The claim is the rule's **output** and not an invariant: a rule kept
/// where it should go and one dropped where it should stay are different lists,
/// and a menu can hold the right *number* of rules in the wrong places.
///
/// The labels come from [`emuterra_ui::menu_bar::OpenMenu::open`] — the rows the
/// painter and the hit map read — so a table edited without the merge, or a merge
/// that stopped being applied, shows up here.
#[test]
fn the_bar_s_groups_are_the_ones_the_rule_gives() {
    let cfg = chrome::ChromeConfig::from_settings(&settings());
    let l = chrome::layout(SIZE, &cfg);
    let b = emuterra_ui::app::Bindings::from_settings(&settings()).expect("the bindings parse");

    // (menu, the labels of the rows that carry a rule, in order) —
    // measured.
    let measured: [(&str, &[&str]); 7] = [
        ("Terminal", &["Commands…", "Close tab", "Exit"]),
        ("Sessions", &["Manage hosts…", "Session browser"]),
        ("View", &["Split into four", "Multi-execution mode"]),
        ("Tools", &["Tunnels…"]),
        ("Settings", &[]),
        ("Macros", &[]),
        ("Help", &["Check for updates…"]),
    ];
    for (label, starts) in measured {
        let open = emuterra_ui::menu_bar::OpenMenu::open(
            label,
            (10.0, l.menu_bar.y + l.menu_bar.h),
            &b,
            &emuterra_ui::menu_bar::MenuBarState::default(),
        )
        .unwrap_or_else(|| panic!("the bar has a `{label}` menu"));
        let drawn: Vec<&str> = open
            .rows
            .iter()
            .filter(|row| row.separator_before)
            .map(|row| row.label.as_str())
            .collect();
        assert_eq!(drawn, starts, "the `{label}` menu's groups");
        assert!(
            open.rows.first().is_some_and(|row| !row.separator_before),
            "the `{label}` menu draws a rule above its first row, and the panel's top \
             edge is not a group"
        );
    }
}

/// **The bar's rules, measured**: seven menus, **nine** rules (the tables
/// author eleven).
///
/// The numbers come from [`emuterra_ui::menu_bar::separators_in`] — the rule
/// applied to the table — and from the **built rows** the painter draws, and the
/// two must agree: the count is only worth having if the drawing is the same
/// answer.
#[test]
fn the_bar_draws_nine_rules_for_its_seven_menus() {
    use emuterra_ui::menu_bar::{menu, separators_in};

    let cfg = chrome::ChromeConfig::from_settings(&settings());
    let l = chrome::layout(SIZE, &cfg);
    let b = emuterra_ui::app::Bindings::from_settings(&settings()).expect("the bindings parse");

    let measured = [
        ("Terminal", 7, 3),
        ("Sessions", 7, 2),
        ("View", 13, 2),
        ("Tools", 4, 1),
        ("Settings", 4, 0),
        ("Macros", 3, 0),
        ("Help", 5, 1),
    ];
    let mut total = 0;
    for (label, rows, rules) in measured {
        let m = menu(label).unwrap_or_else(|| panic!("the bar has a `{label}` menu"));
        assert_eq!(m.entries.len(), rows, "the `{label}` menu's row count");
        assert_eq!(
            separators_in(m.entries),
            rules,
            "the `{label}` menu's rule count"
        );
        let open = emuterra_ui::menu_bar::OpenMenu::open(
            label,
            (10.0, l.menu_bar.y + l.menu_bar.h),
            &b,
            &emuterra_ui::menu_bar::MenuBarState::default(),
        )
        .unwrap_or_else(|| panic!("the bar has a `{label}` menu"));
        let built = open.rows.iter().filter(|row| row.separator_before).count();
        assert_eq!(
            built, rules,
            "the `{label}` menu draws {built} rules and the count says {rules}: the rows \
             the painter reads are the merge rule's answer"
        );
        total += rules;
    }
    assert_eq!(total, 9, "the bar's rules, summed over its seven menus");
}

/// The **bare** letter `c` — no `Alt` — translated by the window.
fn a_letter(c: char) -> emuterra_termcore::Key {
    emuterra_ui::app::key_from(
        winit::keyboard::Key::Character(c.to_string().into()),
        winit::keyboard::ModifiersState::empty(),
    )
}

/// Whether `letter` is free for a row: no earlier row of the menu took it.
///
/// The **bar's** seven are not consulted: `Alt`+letter opens a **menu** and a
/// **bare** letter reaches a **row** of the open menu, so the two gestures never
/// compete and a row may carry the same letter as a menu-bar label.
fn row_letter_is_free(letter: char, taken: &[char]) -> bool {
    !taken
        .iter()
        .any(|other| other.eq_ignore_ascii_case(&letter))
}

/// **An unmarked catalogue value falls back to the table's letter.**
///
/// The English catalogue does not mark (`&`), so every drawn row answers to the
/// same letter the table chose. A marked catalogue (Serbian) is
/// `menu_i18n.rs`'s job.
#[test]
fn an_unmarked_row_answers_to_the_table_s_letter() {
    let b = emuterra_ui::app::Bindings::from_settings(&settings()).expect("the bindings parse");
    let open = emuterra_ui::menu_bar::OpenMenu::open(
        "View",
        (10.0, 24.0),
        &b,
        &emuterra_ui::menu_bar::MenuBarState::default(),
    )
    .expect("the View menu");
    assert_eq!(
        open.rows[0].mnemonic,
        emuterra_ui::menu_bar::MENUS[2].entries[0].mnemonic,
        "an unmarked value did not fall back to the table's letter"
    );
    assert_eq!(
        emuterra_ui::menu_bar::mnemonic_at(2),
        Some(emuterra_ui::menu_bar::MENUS[2].mnemonic),
        "the bar's title did not fall back to the table's letter"
    );
}

/// **Every row that has a free letter carries it, and it is the rule's letter.**
///
/// The rule: a row's letter is the first letter of its label that
/// no earlier row of the same menu has taken. The test recomputes the rule from
/// the labels and compares it with the **table's** field — a typo, a row given a
/// second row's letter, or a row whose field was dropped shows up here.
///
/// The `disabled_reason` branch is the rule's "a row that does nothing gets no
/// letter". **No shipped row is `NotBuilt` today** — every row of all seven
/// menus is built — so that arm is not exercised by the data; it is kept because
/// the day a row returns to being drawn disabled it must not claim a key.
#[test]
fn every_row_that_has_a_free_letter_carries_it() {
    for m in emuterra_ui::menu_bar::MENUS.iter() {
        let mut taken: Vec<char> = Vec::new();
        for row in m.entries.iter() {
            // The rule is over the **English** label: one letter has to serve every
            // language, so the letters were chosen against `en.ftl` and a translation
            // need not carry the English letter. The table holds the key; the English
            // is the catalogue's.
            let label = english(row.label_key);
            let expected = if row.disabled_reason().is_some() {
                None
            } else {
                label
                    .chars()
                    .filter(char::is_ascii_alphabetic)
                    .find(|c| row_letter_is_free(*c, &taken))
            };
            assert_eq!(
                row.mnemonic, expected,
                "the `{}` menu's `{}` row answers to {:?} and the rule gives {:?}",
                m.label, label, row.mnemonic, expected
            );
            if let Some(letter) = row.mnemonic {
                assert!(
                    label.contains(letter),
                    "`{label}` answers to `{letter}`, which its own label does not carry"
                );
                taken.push(letter);
            }
        }
        // And the letters within the menu are different, which the walk above
        // gets from `taken`; this is the claim stated as its own fact.
        let mut letters: Vec<char> = m
            .entries
            .iter()
            .filter_map(|row| row.mnemonic)
            .map(|letter| letter.to_ascii_lowercase())
            .collect();
        let count = letters.len();
        letters.sort_unstable();
        letters.dedup();
        assert_eq!(
            letters.len(),
            count,
            "the `{}` menu gives two rows the same letter: {letters:?}",
            m.label
        );
    }
}

/// **A bare letter reaches the row that carries it** — the classic gesture, for
/// every menu and every row that has a letter.
///
/// `Alt`+letter opens the menu (F1's own test); this is what a person then
/// presses. The menu is opened through the window's own path with nothing
/// highlighted, so a letter that changed nothing cannot pass by leaving the
/// first row where it already was. The upper-case press is made too: the
/// character winit reports follows the layout and `Shift`, and `Alt`/`Shift`+`N`
/// is the same row as `n`.
#[test]
fn a_bare_letter_reaches_the_row() {
    for label in chrome::MENU_ITEMS.iter() {
        let mut app = an_app();
        assert!(
            app.run_chrome_action(ChromeSource::Menu, label),
            "the menu bar's {label} did not open"
        );
        app.refresh_hits(SIZE);
        assert_eq!(
            app.open_menu_selected(),
            None,
            "the menu opened highlighted"
        );
        let rows = app.open_menu_rows();
        let map = app.hit_map();
        for (i, row) in rows.iter().enumerate() {
            let Some(letter) = row.mnemonic else {
                continue;
            };
            for pressed in [letter, letter.to_ascii_uppercase()] {
                assert!(
                    app.menu_bar_key(a_letter(pressed)),
                    "Menu / {label} / {}: `{pressed}` was not the open menu's",
                    row.label
                );
                assert_eq!(
                    app.open_menu_selected(),
                    Some(i),
                    "Menu / {label} / {}: `{pressed}` did not reach it",
                    row.label
                );
                assert_eq!(
                    app.open_menu_label(),
                    Some(*label),
                    "Menu / {label} / {}: `{pressed}` left the menu",
                    row.label
                );
            }
            // The row the letter reached is the row a click reaches: the hit
            // map's own target for this index, at the centre of its band.
            let spot = map
                .menu_rows
                .iter()
                .find(|spot| spot.hit == Hit::MenuRow(i))
                .unwrap_or_else(|| panic!("Menu / {label} / {}: not in the hit map", row.label));
            assert_eq!(
                map.hit_test(
                    spot.band.x + spot.band.w * 0.5,
                    spot.band.y + spot.band.h * 0.5
                ),
                Hit::MenuRow(i),
                "Menu / {label} / {}: the letter's index and the click's target disagree",
                row.label
            );
        }
    }
}

/// **A bare `Alt` press does not close the drop-down.**
///
/// A modifier on its own arrives as `KeyCode::F(0)` (the encoder has no code for
/// `NamedKey::Alt`). The rows underline their letters **while the menu is open**,
/// so pressing `Alt` to see what they answer to must not dismiss the panel that
/// is explaining it — and a mouse-opened menu must survive the same press.
#[test]
fn a_bare_alt_press_keeps_the_dropdown_open() {
    let mut app = an_app();
    assert!(app.run_chrome_action(ChromeSource::Menu, "View"));
    let before = app.open_menu_rows();
    let key = emuterra_ui::app::key_from(
        winit::keyboard::Key::Named(winit::keyboard::NamedKey::Alt),
        winit::keyboard::ModifiersState::ALT,
    );
    assert_eq!(key.code, emuterra_termcore::KeyCode::F(0), "the sentinel");
    assert!(app.menu_bar_key(key), "the press was not consumed");
    assert!(
        app.menu_bar_is_open(),
        "pressing Alt closed the menu whose letters it explains"
    );
    assert_eq!(app.open_menu_label(), Some("View"));
    assert_eq!(app.open_menu_rows(), before, "the rows changed");
    assert_eq!(app.open_menu_selected(), None);
}

/// **A row with no letter answers to no letter — menu by menu.**
///
/// The row the rule leaves without one (`View`'s `Tile tabs — 4×4`, every letter
/// of its label taken by a row above) is still there to be clicked; what it does
/// not do is claim a key. Each menu's own set of letterless rows is asserted, so
/// a letter silently given to one of them — or taken from a row that has one —
/// fails here and not in another menu's count.
#[test]
fn a_row_without_a_letter_answers_to_no_letter() {
    let cfg = chrome::ChromeConfig::from_settings(&settings());
    let l = chrome::layout(SIZE, &cfg);
    let b = emuterra_ui::app::Bindings::from_settings(&settings()).expect("the bindings parse");
    let measured: [(&str, &[&str]); 7] = [
        ("Terminal", &[]),
        ("Sessions", &[]),
        ("View", &["Tile tabs — 4×4"]),
        ("Tools", &[]),
        ("Settings", &[]),
        ("Macros", &[]),
        ("Help", &[]),
    ];
    for (label, without) in measured {
        let open = emuterra_ui::menu_bar::OpenMenu::open(
            label,
            (10.0, l.menu_bar.y + l.menu_bar.h),
            &b,
            &emuterra_ui::menu_bar::MenuBarState::default(),
        )
        .unwrap_or_else(|| panic!("the bar has a `{label}` menu"));
        let letterless: Vec<&str> = open
            .rows
            .iter()
            .filter(|row| row.mnemonic.is_none())
            .map(|row| row.label.as_str())
            .collect();
        assert_eq!(
            letterless, without,
            "the `{label}` menu's rows with no letter"
        );
        for (i, row) in open.rows.iter().enumerate() {
            for letter in ('a'..='z').chain('A'..='Z') {
                if open.row_for_mnemonic(letter) == Some(i) {
                    assert_eq!(
                        row.mnemonic.map(|m| m.to_ascii_lowercase()),
                        Some(letter.to_ascii_lowercase()),
                        "Menu / {label} / {}: `{letter}` reached a row that does not state it",
                        row.label
                    );
                }
            }
        }
    }
}

/// A real pointer path: the pointer arrives on a label, then the button goes down
/// there. The window's press handler offers the click to the open menu first
/// (`menu_click`) and only a click the menu did not take reaches `click_at`.
fn point_and_click(app: &mut TerminalApp, at: (f32, f32)) {
    app.on_pointer_moved(at.0, at.1);
    if !app.menu_click(at) {
        app.click_at(at.0, at.1);
    }
}

/// With *View* open, the pointer arrives on *Tools* (the hover switches) and the
/// click that follows keeps *Tools* open: the press began with a different menu
/// open.
#[test]
fn a_click_after_hovering_to_another_label_keeps_that_menu_open() {
    let mut app = an_app_with_a_frame();
    app.run_chrome_action(ChromeSource::Menu, "View");
    app.refresh_hits(SIZE);
    let at = label_centre(&app.hit_map(), "Tools");
    point_and_click(&mut app, at);
    assert_eq!(app.open_menu_label(), Some("Tools"));
}

/// A click on the label whose menu was already open before the pointer arrived
/// on it closes it.
#[test]
fn a_click_on_the_label_whose_menu_was_open_closes_it() {
    let mut app = an_app_with_a_frame();
    app.run_chrome_action(ChromeSource::Menu, "View");
    app.refresh_hits(SIZE);
    let at = label_centre(&app.hit_map(), "View");
    point_and_click(&mut app, at);
    assert!(
        !app.menu_bar_is_open(),
        "the open label's click did not close it"
    );
}

/// With no menu open, a click on a label opens its menu.
#[test]
fn a_click_on_a_label_with_no_menu_open_opens_it() {
    let mut app = an_app_with_a_frame();
    let at = label_centre(&app.hit_map(), "Tools");
    point_and_click(&mut app, at);
    assert_eq!(app.open_menu_label(), Some("Tools"));
}

/// *Tools → Port forwarding* opens a **collapsed** sidebar: a narrow window
/// collapses the sidebar by itself, and the command used to switch to the
/// Tunnels panel without showing it, so it looked as if it did nothing.
#[test]
fn port_forwarding_opens_a_collapsed_sidebar() {
    let mut app = an_app();
    if !app.sidebar_is_collapsed() {
        app.toggle_sidebar();
    }
    assert!(app.sidebar_is_collapsed(), "the fixture starts collapsed");
    app.open_tunnels_panel();
    assert!(
        !app.sidebar_is_collapsed(),
        "the Tunnels panel lives in the sidebar, so the sidebar is shown"
    );
}
