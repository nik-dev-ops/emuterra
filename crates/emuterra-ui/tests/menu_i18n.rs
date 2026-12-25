//! **The bar, its drop-downs and the context menu speak the person's
//! language**.
//!
//! ## What this file proves
//!
//! The rows' tables are `const` and hold each row's **catalogue key**; the
//! sentences are in `assets/i18n/<language>.ftl` and are read **when the row is
//! drawn**. `tests/menu_catalogue.rs` proves the tables hold keys and that
//! every key is in both catalogues, and `src/context_menu.rs`'s and
//! `tests/menu_*.rs`'s rule tests prove the letters against the **English**
//! text. What none of them can prove alone is the thing the person sees: that a
//! window in Serbian draws Serbian, with the Serbian letter underlined.
//!
//! The mnemonic is the catalogue's **own** (the Win32 marker, step 4 of the
//! corrected plan): a value may carry `&` before its letter, each language
//! chooses its own, and the table's letter is the English fallback. The tests
//! here cover both: a marked value wins, an unmarked one falls back, and the
//! Serbian underline lands on the Serbian glyph.
//!
//! It is a binary of its own because the translator is **global**: a test that
//! installs one inside a binary full of other tests would change their language
//! half way through, and the harness runs them in parallel.

use emuterra_session::i18n::{self, split_marker, Translator};
use emuterra_session::{paths::Paths, Settings};
use emuterra_ui::a11y::{self, Contents};
use emuterra_ui::app::Focus;
use emuterra_ui::chrome::{self, ChromeConfig, ChromeState, ContextMenuState, Hit};
use emuterra_ui::menu_bar::{MenuBarState, OpenMenu, MENUS};

/// Installs the shipped Serbian catalogue **once** in this binary.
fn speak_serbian() {
    static ONCE: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    ONCE.get_or_init(|| i18n::install(Translator::for_language("sr-Latn")));
}

/// The bundled test face.
fn test_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// The window as the painter and the accessibility tree see it: no sessions, a
/// menu bar title list, at most one drop-down and one context menu.
fn a_state<'a>(
    menu: &'a [String],
    menu_bar: Option<&'a OpenMenu>,
    context: Option<&'a ContextMenuState>,
    alt_held: bool,
) -> ChromeState<'a> {
    ChromeState {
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
        menu_bar,
        tooltip: None,
        menu,
        toolbar: &[],
        tabs: &[],

        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree: &[],
        uncollapsed: &[],
        sessions_empty: None,
        selected_row: None,
        status: chrome::StatusStrip::default(),
        sidebar_search: None,
        side_tab: chrome::SideTab::Sessions,
        overlay: &[],
        context,
        hovered: None,
        pressed: None,
        scrollbar: chrome::Scrollbar::default(),
        home: None,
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

fn bindings() -> emuterra_ui::app::Bindings {
    emuterra_ui::app::Bindings::from_settings(&Settings::default()).expect("the bindings parse")
}

/// **The drop-down's rows are the catalogue's sentences.**
#[test]
fn the_drop_downs_speak_the_serbian_catalogue() {
    speak_serbian();
    let open = OpenMenu::open("View", (10.0, 30.0), &bindings(), &MenuBarState::default())
        .expect("the View menu");

    let labels: Vec<&str> = open.rows.iter().map(|row| row.label.as_str()).collect();
    assert!(
        labels.contains(&"Prikaži bočnu traku"),
        "the row is not the Serbian catalogue's: {labels:?}"
    );
    assert!(
        labels.contains(&"Podeli na četiri"),
        "the row is not the Serbian catalogue's: {labels:?}"
    );
    assert!(
        !labels.contains(&"Show sidebar"),
        "the drop-down drew the English text over the Serbian catalogue: {labels:?}"
    );
    assert!(
        !labels.iter().any(|label| label.contains('&')),
        "a mnemonic marker was drawn as text: {labels:?}"
    );
}

/// **The bar's seven titles are the catalogue's sentences**, and the letter
/// comes from the catalogue when the value marks one.
#[test]
fn the_bar_titles_speak_the_serbian_catalogue() {
    speak_serbian();
    let titles = emuterra_ui::menu_bar::titles();
    assert_eq!(
        titles,
        vec![
            "Terminal",
            "Sesije",
            "Prikaz",
            "Alati",
            "Podešavanja",
            "Makroi",
            "Pomoć",
        ],
        "the bar drew something other than the Serbian catalogue's seven titles"
    );
    assert!(
        !titles.iter().any(|title| title == "View"),
        "the bar drew the English identity over the Serbian catalogue"
    );
    // The *View* title is marked `&Prikaz`; the table's English fallback is `V`.
    assert_eq!(
        emuterra_ui::menu_bar::mnemonic_at(2),
        Some('P'),
        "the catalogue's marked letter did not win over the table's `V`"
    );
    assert_ne!(
        MENUS[2].mnemonic, 'P',
        "the table's letter and the marked one are the same, so this proves nothing"
    );
}

/// **The syntax submenu's six rows are the catalogue's sentences too.**
///
/// The rows used to be English sentences from the terminal's preset table; the
/// menu now reads the catalogue, while `emt syntax ls` keeps the English
/// (a command's output).
#[test]
fn the_syntax_submenu_speaks_the_serbian_catalogue() {
    speak_serbian();
    let items = emuterra_ui::context_menu::built_in_items();
    let labels: Vec<&str> = items.iter().map(|item| item.label.as_str()).collect();
    assert_eq!(
        labels,
        vec![
            "Bez isticanja",
            "Standardne ključne reči",
            "Unix skripta shella",
            "Cisco (mrežna konfiguracija)",
            "Perl sintaksa",
            "SQL sintaksa",
        ],
        "the submenu is not the Serbian catalogue's"
    );
    assert!(
        !labels.contains(&"None"),
        "the submenu kept the terminal's English label"
    );
}

/// **The context menu's painted rows are the catalogue's sentences.**
///
/// The table holds keys and the one painter (`chrome::paint`) reads the
/// catalogue; a painter that drew `context.copy` would be a menu of keys.
#[test]
fn the_context_menu_speaks_the_serbian_catalogue() {
    speak_serbian();
    let settings = Settings::default();
    let cfg = ChromeConfig::from_settings(&settings);
    let l = chrome::layout((1200, 800), &cfg);
    let font = test_font();
    let open = ContextMenuState::at((40.0, 60.0));
    let state = a_state(&[], None, Some(&open), false);
    let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
    let painted = chrome::paint(
        &font,
        &mut emuterra_ui::icons::no_icons(),
        &l,
        &cfg,
        &state,
        &map,
    );

    let drawn: Vec<&str> = painted
        .labels
        .iter()
        .map(|label| label.text.as_str())
        .collect();
    assert!(
        drawn.contains(&"Kopiraj"),
        "the context menu drew no Serbian row: {drawn:?}"
    );
    assert!(
        !drawn.contains(&"Copy"),
        "the context menu drew the English text over the Serbian catalogue"
    );
    assert!(
        !drawn.iter().any(|label| label.contains('&')),
        "a mnemonic marker was painted as text"
    );
}

/// **A marked letter wins; an unmarked value falls back to the table's.**
///
/// The English catalogue does not mark, so its values answer to the table's
/// letter — that is the fallback the window has always had. The Serbian
/// catalogue marks, so the same row answers to a Serbian letter.
#[test]
fn a_marked_letter_wins_and_an_unmarked_one_falls_back() {
    speak_serbian();

    // The table's letter for *View* and for *Show sidebar* is `V` / `S`; the
    // Serbian values mark `P` / `P` instead.
    let english = i18n::builtin("en").expect("the English catalogue");
    let view = split_marker(english.get("menu-view").expect("the title"));
    let sidebar = split_marker(english.get("menu-view.show-sidebar").expect("the row"));
    assert_eq!(view.letter, None, "the English title is unmarked");
    assert_eq!(sidebar.letter, None, "the English row is unmarked");
    assert_eq!(
        MENUS[2].mnemonic, 'V',
        "the unmarked value falls back to the table's `V`"
    );
    assert_eq!(
        MENUS[2].entries[0].mnemonic,
        Some('S'),
        "the unmarked row falls back to the table's `S`"
    );

    let open = OpenMenu::open("View", (10.0, 30.0), &bindings(), &MenuBarState::default())
        .expect("the View menu");
    assert_eq!(
        open.rows[0].mnemonic,
        Some('P'),
        "the Serbian row's marked `P` did not win over the table's `S`"
    );
    assert_eq!(
        emuterra_ui::menu_bar::mnemonic_at(2),
        Some('P'),
        "the Serbian title's marked `P` did not win over the table's `V`"
    );
}

/// **Every row of every menu underlines a letter that is in its own text.**
///
/// The Serbian window draws the **Serbian** label, and the underline is the
/// **marker's** position in it. So a row whose Serbian label marks no letter
/// — or whose marker stands where there is no letter — draws **no underline**,
/// and the person has **no way to know** which key answers the row. The
/// table's English letter is only a **fallback**: it is the letter of the
/// *English* text, and the Serbian text need not hold it.
#[test]
fn every_row_underlines_a_letter_that_is_in_its_own_text() {
    speak_serbian();
    for title in [
        "Terminal", "Sessions", "View", "Tools", "Settings", "Macros", "Help",
    ] {
        let open = OpenMenu::open(title, (10.0, 30.0), &bindings(), &MenuBarState::default())
            .unwrap_or_else(|| panic!("the {title} menu"));
        for row in &open.rows {
            let Some(byte) = row.mnemonic_byte else {
                panic!(
                    "the {title} menu's row {:?} draws no underline - the catalogue's \
                     value marks no letter",
                    row.label
                );
            };
            let glyph = row.label.get(byte..).unwrap_or_default().chars().next();
            assert_eq!(
                glyph, row.mnemonic,
                "the {title} menu's row {:?} underlines {:?} at byte {byte}, which is not \
                 the letter it answers to",
                row.label, row.mnemonic
            );
        }
    }
}

/// **The Serbian row's underline lands on the Serbian glyph.**
///
/// The painter finds the letter in the **stripped** text, so it must underline
/// the glyph the person reads — not the English letter, and not the `&`.
#[test]
fn the_serbian_underline_lands_on_the_serbian_glyph() {
    speak_serbian();
    let settings = Settings::default();
    let cfg = ChromeConfig::from_settings(&settings);
    let l = chrome::layout((1200, 800), &cfg);
    let font = test_font();
    let m = chrome::Measurer::new(&font, cfg.font_px);
    let menu = emuterra_ui::menu_bar::titles();
    let open = OpenMenu::open("View", (10.0, 30.0), &bindings(), &MenuBarState::default())
        .expect("the View menu");
    let state = a_state(&menu, Some(&open), None, false);
    let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
    let painted = chrome::paint(
        &font,
        &mut emuterra_ui::icons::no_icons(),
        &l,
        &cfg,
        &state,
        &map,
    );

    let letter = open.rows[0].mnemonic.expect("the row answers to a letter");
    let label = painted
        .labels
        .iter()
        .find(|label| label.text == open.rows[0].label)
        .expect("the drop-down drew its first row");
    let byte = label
        .text
        .find(letter)
        .unwrap_or_else(|| panic!("`{}` does not carry `{letter}`", label.text));
    let glyph = &label.text[byte..byte + letter.len_utf8()];
    let x = label.x + m.width(&label.text[..byte]);
    let y = label.y + m.ascent() + 1.0;
    let w = m.width(glyph);
    let lines: Vec<_> = painted
        .rects
        .iter()
        .filter(|r| {
            (r.x - x).abs() < 0.01
                && (r.y - y).abs() < 0.01
                && (r.w - w).abs() < 0.01
                && (r.h - 1.0).abs() < 0.01
        })
        .collect();
    assert_eq!(
        lines.len(),
        1,
        "no hairline under `{letter}` in `{}` at the Serbian glyph's measured place",
        label.text
    );
}

/// **The settings choose the language before the first paint** (the corrected
/// plan's step 5).
///
/// The binary calls [`emuterra_ui::app::install_language`] after it has read
/// `settings.toml`; this is that call, with a real settings file, and the
/// catalogue it names is the one every later read sees.
#[test]
fn the_settings_choose_the_language_before_the_first_paint() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("settings.toml");
    std::fs::write(&path, "ui.language = \"sr-Latn\"\n").expect("the settings file");
    let settings = Settings::load(&path).expect("the settings load");
    assert_eq!(
        settings.get_str("ui.language"),
        Some("sr-Latn"),
        "the file does not name the catalogue this test installs"
    );

    let mut paths = Paths::resolve();
    paths.config = dir.path().to_path_buf();
    emuterra_ui::app::install_language(&settings, &paths);

    assert_eq!(
        emuterra_ui::menu_bar::titles()[2],
        "Prikaz",
        "the window did not pick up `ui.language`"
    );
    assert_eq!(
        emuterra_session::tr!("context.copy"),
        "&Kopiraj",
        "the installed catalogue is not the Serbian one"
    );
}

/// **The surfaces the i18n plan's moved name their words in the catalogue**.
///
/// The tables hold the **key** of a row and the sentence is the catalogue's:
/// this test is the other half of the gate — the key names the sentence the
/// window drew before the move, so the picture does not move, and the
/// Serbian row is a translation and not a copy of the English one.
#[test]
fn the_moved_surfaces_name_their_words_in_the_catalogue() {
    let english = i18n::builtin("en").expect("the English catalogue");
    let serbian = i18n::builtin("sr-Latn").expect("the Serbian catalogue");

    // The side tabs' four names: the English the strip named them by.
    for (tab, name) in emuterra_ui::chrome::SIDE_TABS
        .iter()
        .zip(["Sessions", "Tools", "Macros", "SFTP"])
    {
        assert_eq!(
            english.get(tab.key()),
            Some(name),
            "the tab's English is not the name the strip gave it"
        );
    }

    // The first-run steps: the titles and the buttons.
    for (step, (title, button)) in emuterra_ui::onboarding::ONBOARDING_STEPS.iter().zip([
        ("Import hosts or add one", "Import or add host…"),
        ("Connect to a host", "Connect…"),
        ("Find remote files", "Open SFTP"),
    ]) {
        assert_eq!(
            english.get(step.title_key),
            Some(title),
            "the step's English title is not the one the page drew"
        );
        assert_eq!(
            english.get(step.button_key),
            Some(button),
            "the step's English button is not the one the page drew"
        );
    }
    assert_eq!(
        english.get(emuterra_ui::onboarding::DO_NOT_SHOW_LABEL_KEY),
        Some("Do not show again"),
        "the persistent dismissal control has the wrong label"
    );

    // The image menu's four rows.
    let cfg = emuterra_ui::images::ImageConfig::from_settings(&Settings::default());
    for (item, label) in emuterra_ui::image_actions::menu_items(&cfg).iter().zip([
        "Save as…",
        "Open with…",
        "Copy PNG",
        "Zoom",
    ]) {
        assert_eq!(
            english.get(item.key),
            Some(label),
            "the image menu's English row is not the one the menu drew"
        );
    }

    // The tree's own names: the four sentences the screen reader hears.
    for (key, name) in [
        ("a11y.previous-value", "Previous value"),
        ("a11y.next-value", "Next value"),
        ("a11y.choose-value", "Choose a value"),
        ("a11y.tabs", "Tabs"),
        ("a11y.buttons", "Buttons"),
    ] {
        assert_eq!(
            english.get(key),
            Some(name),
            "the tree's English name is not the one the tree gave"
        );
    }

    // Every key of the moved surfaces is in **both** catalogues, and the
    // Serbian row is a translation and not a copy of the English one.
    let mut keys: Vec<&str> = Vec::new();
    keys.extend(emuterra_ui::chrome::SIDE_TAB_KEYS);
    keys.push(emuterra_ui::chrome::HOME_START_LABEL_KEY);
    keys.push(emuterra_ui::chrome::HOME_RECENT_LABEL_KEY);
    keys.push(emuterra_ui::onboarding::DO_NOT_SHOW_LABEL_KEY);
    keys.push("onboarding.done");
    keys.push("onboarding.skip-step");
    for step in emuterra_ui::onboarding::ONBOARDING_STEPS.iter() {
        keys.push(step.title_key);
        keys.push(step.button_key);
        keys.push(step.detail_key);
    }
    for item in emuterra_ui::image_actions::menu_items(&cfg).iter() {
        keys.push(item.key);
    }
    for row in emuterra_ui::help::PLAN_BINDINGS.iter() {
        keys.push(row.action_key);
    }
    for key in keys {
        let english_text = english
            .get(key)
            .unwrap_or_else(|| panic!("`{key}` is not in the English catalogue"));
        let serbian_text = serbian
            .get(key)
            .unwrap_or_else(|| panic!("`{key}` is not in the Serbian catalogue"));
        // An **acronym** is the same in every language — `SFTP` is not an
        // English word that was left untranslated — and a row that is one is
        // the only row allowed to be its own translation.
        let acronym = !english_text.chars().any(|c| c.is_lowercase());
        if !acronym {
            assert_ne!(
                english_text, serbian_text,
                "`{key}` is the English text in the Serbian catalogue: it is a copy and not a \
                 translation"
            );
        }
    }
}

/// **The moved surfaces speak the Serbian catalogue**.
///
/// The tables hold keys and the surfaces read the catalogue where they draw,
/// so a Serbian window draws Serbian — the half of the work the English
/// identities cannot prove.
#[test]
fn the_moved_surfaces_speak_the_serbian_catalogue() {
    speak_serbian();

    assert_eq!(
        emuterra_ui::chrome::SideTab::Sessions.label(),
        "Sesije",
        "the side tab's name is not the Serbian catalogue's"
    );
    assert_eq!(
        emuterra_ui::onboarding::ONBOARDING_STEPS[0].title(),
        "Uvezite hostove ili dodajte host",
        "the step's title is not the Serbian catalogue's"
    );
    assert_eq!(
        emuterra_ui::onboarding::ONBOARDING_STEPS[0].button(),
        "Uvezi ili dodaj host…",
        "the step's button is not the Serbian catalogue's"
    );
    assert_eq!(
        emuterra_ui::onboarding::do_not_show_label(),
        "Ne prikazuj ponovo",
        "the global dismissal label is not the Serbian catalogue's"
    );
    let cfg = emuterra_ui::images::ImageConfig::from_settings(&Settings::default());
    assert_eq!(
        emuterra_ui::image_actions::menu_items(&cfg)[0].label(),
        "Sačuvaj kao…",
        "the image menu's row is not the Serbian catalogue's"
    );
    assert_eq!(
        emuterra_ui::chrome::home_start_label(),
        "Pokreni lokalni terminal",
        "the home page's button is not the Serbian catalogue's"
    );
    assert_eq!(
        emuterra_ui::help::PLAN_BINDINGS[0].action(),
        "Nova kartica",
        "the help row's action is not the Serbian catalogue's"
    );
}

/// **The screen reader's names are the drawn ones**.
///
/// The bar's label, the open drop-down's name and the context rows' names are
/// the catalogue's; the English identities (`View`, `Copy`) are not announced
/// next to Serbian items.
#[test]
fn the_screen_reader_speaks_the_drawn_language() {
    speak_serbian();
    let menu = emuterra_ui::menu_bar::titles();
    let open = OpenMenu::open("View", (10.0, 30.0), &bindings(), &MenuBarState::default())
        .expect("the View menu");
    let context = ContextMenuState::at((40.0, 60.0));
    let state = a_state(&menu, Some(&open), Some(&context), false);
    let contents = Contents {
        title: "emuterra",
        chrome: &state,
        modal: None,
        terminal: None,
        focus: Focus::Terminal,
        tab_overflow: false,
        sheet_arrows: false,
    };
    let tree = a11y::tree(&contents);

    // The open drop-down's own name.
    let drop_down = tree
        .update
        .nodes
        .iter()
        .map(|(_, node)| node)
        .find(|node| node.role() == accesskit::Role::Menu && node.label() == Some("Prikaz"))
        .unwrap_or_else(|| {
            let names: Vec<&str> = tree
                .update
                .nodes
                .iter()
                .filter_map(|(_, node)| node.label())
                .collect();
            panic!("no drop-down called `Prikaz`: {names:?}")
        });
    assert_eq!(drop_down.label(), Some("Prikaz"));

    // A context menu row's name: the first row is *Copy* — *Kopiraj* here.
    let id = tree
        .node(&Hit::ContextItem(0))
        .expect("the first context row is in the tree");
    let row = tree
        .update
        .nodes
        .iter()
        .find(|(node_id, _)| *node_id == id)
        .map(|(_, node)| node)
        .expect("the row's node");
    assert_eq!(
        row.label(),
        Some("Kopiraj"),
        "the screen reader announced the English identity for a Serbian row"
    );
}

/// **The tree's own names are pinned to the sentences the tree gave**.
///
/// The `a11y.*` rows are the sentences the tree's source wrote, byte for
/// byte: a row that is a word different is a screen reader that says another
/// word, and a picture that moves. The list below is the **whole** namespace,
/// and every row of it is pinned here — so a row that drifts is a failing
/// test and not a silent change.
#[test]
fn the_accessibility_tree_names_are_pinned_to_the_sentences_the_tree_gave() {
    let english = i18n::builtin("en").expect("the English catalogue");
    for (key, name) in [
        ("a11y.menu-bar", "Menu bar"),
        ("a11y.toolbar", "Toolbar"),
        ("a11y.sidebar", "Sidebar"),
        ("a11y.quick-connect", "Quick connect"),
        ("a11y.sessions", "Sessions"),
        ("a11y.connected", "connected"),
        ("a11y.connection-connected", "Connected to { $endpoint }"),
        (
            "a11y.connection-failed",
            "Connection to { $endpoint } failed",
        ),
        ("a11y.remote-path", "Remote path"),
        ("a11y.tunnels", "Tunnels"),
        ("a11y.macros", "Macros"),
        ("a11y.tabs", "Tabs"),
        ("a11y.scroll-tabs-left", "Scroll tabs left"),
        ("a11y.scroll-tabs-right", "Scroll tabs right"),
        // The session sheet's strip arrows — the previous/next part
        // buttons a reader hears only while the strip overflows.
        ("a11y.sheet-prev", "Previous"),
        ("a11y.sheet-next", "Next"),
        // The Rust form of the placeholder: the row is the sentence the tree's
        // `format!` wrote, byte for byte.
        ("a11y.close", "Close {name}"),
        ("local-shell.new", "New local shell"),
        ("a11y.session", "Session"),
        ("a11y.tiles", "Tiles"),
        ("a11y.previous-page-of-tiles", "Previous page of tiles"),
        ("a11y.next-page-of-tiles", "Next page of tiles"),
        ("a11y.home", "Home"),
        ("a11y.start-local-terminal", "Start local terminal"),
        ("a11y.skip-first-run-steps", "Skip the first-run steps"),
        ("a11y.terminal", "Terminal"),
        ("a11y.categories", "Categories"),
        ("a11y.search-settings", "Search settings"),
        ("a11y.settings", "Settings"),
        ("a11y.scroll-up", "Scroll up"),
        ("a11y.scroll-down", "Scroll down"),
        ("a11y.regular-expression", "Regular expression"),
        ("a11y.case-sensitive", "Case sensitive"),
        // The scrollback search's **needle** and the sidebar's **filter
        // box** — the two controls that had no target and no name before.
        ("a11y.search-pattern", "Search pattern"),
        // The scrollback search strip's three buttons — the reader hears
        // which match each button goes to.
        ("a11y.search-prev", "Previous match"),
        ("a11y.search-next", "Next match"),
        ("a11y.search-close", "Close search"),
        ("a11y.host-filter", "Filter hosts"),
        ("a11y.sidebar-width", "Sidebar width"),
        ("a11y.pane-divider", "Pane divider"),
        ("a11y.scrollback", "Scrollback"),
        ("a11y.jump-to-the-bottom", "Jump to the bottom"),
        ("a11y.menu", "Menu"),
        ("a11y.syntax-highlighting", "Syntax highlighting"),
        ("a11y.previous-value", "Previous value"),
        ("a11y.next-value", "Next value"),
        ("a11y.buttons", "Buttons"),
        ("a11y.list", "List"),
        // The **colour picker**  — the row's
        // swatch, which names the row **and** carries the effective colour, and
        // the sheet's own three controls.
        ("a11y.colour-chip", "{ $label } colour"),
        ("a11y.colour-hue", "Hue"),
        ("a11y.colour-square", "Saturation and brightness"),
        ("a11y.colour-hex", "Hex colour value"),
        // The **scrollbar's** own name and the **tags** the tree's
        // chips carry — the rows that were in the catalogue and not in this
        // list, so the namespace had a row nobody held still.
        ("a11y.scroll", "Scroll"),
        ("a11y.tag-filter", "Filter by tag { $tag }"),
        ("a11y.tag-remove", "Remove tag { $tag }"),
    ] {
        assert_eq!(
            english.get(key),
            Some(name),
            "the tree's `{key}` is not the name the tree gave"
        );
    }

    // The namespace is exactly these rows: a row that was added and not
    // pinned here is a row nothing holds still.
    let rows: Vec<&str> = english
        .keys()
        .filter(|key| key.starts_with("a11y."))
        .collect();
    assert_eq!(rows.len(), 55, "the tree's namespace holds 55 rows");
}

/// **The sheet's arrow names are Serbian too**: the two rows the tree reads
/// for the strip's arrows exist in the Serbian catalogue, and say the same
/// thing in that language.
#[test]
fn the_sheets_arrow_names_are_serbian_too() {
    let serbian = i18n::builtin("sr-Latn").expect("the Serbian catalogue");
    assert_eq!(serbian.get("a11y.sheet-prev"), Some("Prethodno"));
    assert_eq!(serbian.get("a11y.sheet-next"), Some("Sledeće"));
}

/// **The host count is counted the language's way**.
///
/// The row a count takes is the **catalogue's** rule and not the window's
/// arithmetic: Serbian counts two to four as *few*, so a Serbian window says
/// *2 hosta* and not the English *2 hosts*.
#[test]
fn the_host_count_is_counted_the_catalogues_way() {
    speak_serbian();

    let line = |hosts: usize| {
        chrome::home_texts(&chrome::HomeContent {
            hosts,
            config_path: None,
            quick_connect: emuterra_ui::chrome::QuickConnect::Hint,
            onboarding: &[],
            recent_connections: &[],
            recent_enabled: true,
        })
        .hosts
    };

    assert_eq!(line(1), "1 host — dvokliknite jedan u bočnoj traci");
    assert_eq!(
        line(2),
        "2 hosta — dvokliknite jedan u bočnoj traci",
        "two to four are *few* in Serbian, and the English plural is not the Serbian one"
    );
    assert_eq!(line(5), "5 hostova — dvokliknite jedan u bočnoj traci");
    assert_eq!(
        line(22),
        "22 hostova — dvokliknite jedan u bočnoj traci",
        "the source is left out when the caller never said one"
    );

    // The **English** window keeps the sentences it drew: English has one
    // plural for "not one". The rows are read from the catalogue and not from
    // a translator — the translator of this binary is global, and a test that
    // installs one changes the language of every other test in the binary.
    let english = i18n::builtin("en").expect("the English catalogue");
    for (key, sentence) in [
        (
            "home.hosts-one",
            "{ $n } host — double-click one in the sidebar",
        ),
        (
            "home.hosts-few",
            "{ $n } hosts — double-click one in the sidebar",
        ),
        (
            "home.hosts-many",
            "{ $n } hosts — double-click one in the sidebar",
        ),
        (
            "home.hosts-one-from",
            "{ $n } host from { $source } — double-click one in the sidebar",
        ),
        (
            "home.hosts-few-from",
            "{ $n } hosts from { $source } — double-click one in the sidebar",
        ),
        (
            "home.hosts-many-from",
            "{ $n } hosts from { $source } — double-click one in the sidebar",
        ),
    ] {
        assert_eq!(
            english.get(key),
            Some(sentence),
            "the English row `{key}` is not the sentence the page drew"
        );
    }
}

/// **The tile view's two sentences are the catalogue's**.
///
/// The *Exit* button and the checkbox beside a tile were English in the tree
/// and in the tile view; they are the catalogue's now, and the tree and the
/// tile view read the **same** rows — so a screen reader says what is on the
/// screen.
#[test]
fn the_tile_view_speaks_the_catalogue() {
    let english = i18n::builtin("en").expect("the English catalogue");
    assert_eq!(
        english.get("tile-view.exit"),
        Some("Exit"),
        "the *Exit* button is not the sentence the grid drew"
    );
    assert_eq!(
        english.get("tile-view.check-label"),
        Some("Exclude \"{title}\" from MultiExec mode"),
        "the checkbox is not the sentence the tile view drew"
    );

    speak_serbian();
    assert_eq!(
        emuterra_ui::tile_view::check_label("web-1"),
        "Isključi \"web-1\" iz režima paralelnog izvršavanja",
        "the tile's checkbox is not the Serbian catalogue's"
    );
}

/// **The image menu's note is one sentence in one language**.
///
/// The note's frame was English while the four names inside it were the
/// catalogue's, so a Serbian window said *"image selected — Sačuvaj kao…
/// (the menu is not drawn yet)"*. The frame is the catalogue's now.
#[test]
fn the_image_menu_s_note_is_one_sentence_in_one_language() {
    let english = i18n::builtin("en").expect("the English catalogue");
    assert_eq!(
        english.get("image-menu.note"),
        Some("image selected — {names}"),
        "the note is not the sentence the strip drew"
    );
    assert_eq!(
        english.get("image-menu.off"),
        Some("image actions are off (images.actions = none)"),
        "the line that says the menu is off is not the sentence the strip drew"
    );

    let serbian = i18n::builtin("sr-Latn").expect("the Serbian catalogue");
    let note = serbian
        .get("image-menu.note")
        .expect("the Serbian catalogue has the note");
    assert!(
        !note.contains("image selected"),
        "the Serbian note is the English frame: {note}"
    );
    assert!(
        !note.contains("not drawn yet"),
        "the frame is English: {note}"
    );

    // And the **note the window writes** is the catalogue's, in one language:
    // the Serbian frame and the Serbian names.
    speak_serbian();
    let cfg = emuterra_ui::images::ImageConfig::from_settings(&Settings::default());
    let items = emuterra_ui::image_actions::menu_items(&cfg);
    let note = emuterra_ui::image_actions::note(items);
    assert_eq!(
        note, "izabrana slika — Sačuvaj kao…, Otvori sa…, Kopiraj PNG, Uvećaj",
        "the note is not the Serbian catalogue's sentence"
    );
    assert!(
        !note.contains("image selected"),
        "the note is the English frame: {note}"
    );

    // The menu that is **off** says so in the same language.
    let off = emuterra_ui::image_actions::note(&[]);
    assert_eq!(
        off, "akcije nad slikama su isključene (images.actions = none)",
        "the line that says the menu is off is not the Serbian catalogue's"
    );
}
