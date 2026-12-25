//! The **Help page** — the rows, and the search over them.
//!
//! ## What is under test
//!
//! The **model**, and the two rules the page cannot break:
//!
//! * the rows are the **one** table — `help::PLAN_BINDINGS` resolved through
//!   the window's bindings — and the page holds no second list;
//! * the search reaches **every** binding, case-insensitively, over the
//!   action's name, the keys and the description;
//! * the **About facts** are **not** here: they are the Settings page's About
//!   category, and the Help page **links** to them.

use emuterra_ui::app::{Bindings, TerminalApp};
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::help_page::{binding_lines, binding_rows, search_hits};

/// A window with **one live session** and the schema's own settings.
///
/// The same shape `tests/modal.rs` uses: a window whose copy has no session
/// is a different window, and a claim about the *window* would then be
/// measuring a refusal instead of the rule.
fn an_app() -> TerminalApp {
    let s = emuterra_session::Settings::default();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    TerminalApp::with_session(
        "help",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&s),
    )
}

/// A named key, as the window's own key table says it.
fn named(n: winit::keyboard::NamedKey) -> emuterra_termcore::Key {
    emuterra_ui::app::key_from(
        winit::keyboard::Key::Named(n),
        winit::keyboard::ModifiersState::empty(),
    )
}

/// The **backspace**, as the window's own key table says it.
fn backspace() -> emuterra_termcore::Key {
    emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Backspace,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// A typed character, as the window's own key table says it.
fn typed(c: char) -> emuterra_termcore::Key {
    emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Char(c),
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// The bindings the window would have with the default settings.
fn bindings() -> Bindings {
    Bindings::from_settings(&emuterra_session::Settings::default()).expect("the bindings parse")
}

/// The page's rows.
fn rows() -> Vec<emuterra_ui::help_page::BindingRow> {
    binding_rows(&bindings())
}

/// The rows' text, one line per row.
fn text() -> String {
    binding_lines(&bindings()).join("\n")
}

/// The rows are the **shared table**'s — the panel's table, resolved through
/// this person's bindings.
///
/// The page holds no second list: a row the panel shows and a row the page
/// shows cannot be different, because there is only one table.
#[test]
fn the_rows_are_the_shared_tables_own() {
    let rows = rows();
    for plan_row in emuterra_ui::help::PLAN_BINDINGS {
        // The table holds the row's **key**; the name a person reads is the
        // catalogue's, and the two are one fact.
        let action = emuterra_session::tr!(plan_row.action_key);
        let Some(row) = rows.iter().find(|row| row.action == action) else {
            panic!("the page has no row for {}", plan_row.action_key);
        };
        assert_eq!(
            row.section,
            emuterra_ui::help_page::KEYBOARD_SECTION,
            "the row is under the keyboard's heading: {}",
            plan_row.action_key
        );
        // The keys are **this person's**: a row that shows the schema's
        // default would be a row the person cannot use.
        assert!(
            !row.keys.is_empty(),
            "the row has keys: {}",
            plan_row.action_key
        );
        assert_eq!(
            row.planned,
            matches!(plan_row.route, emuterra_ui::help::Route::Planned(_)),
            "the row says whether it has a key yet: {}",
            plan_row.action_key
        );
    }
}

/// The search reaches **every** binding — by the action's name.
///
/// The name is what a person remembers, and a table that cannot be searched
/// by the thing a person remembers is a table of a hundred scrolls.
#[test]
fn the_search_reaches_every_binding() {
    let rows = rows();
    for plan_row in emuterra_ui::help::PLAN_BINDINGS {
        let action = emuterra_session::tr!(plan_row.action_key);
        let hits = search_hits(&rows, &action);
        assert!(
            hits.iter().any(|index| rows[*index].action == action),
            "the search for {:?} finds the row: {hits:?}",
            plan_row.action_key
        );
    }
}

/// The search is **case-insensitive**, and it matches the **name**, the
/// **sequence** and the **description**.
#[test]
fn the_search_is_case_insensitive_over_the_three_fields() {
    let rows = rows();
    // The name, in another case.
    let name = rows
        .iter()
        .find(|row| {
            !row.action.is_empty() && row.action.chars().next().is_some_and(char::is_alphabetic)
        })
        .expect("a row with a name");
    let lower = name.action.to_lowercase();
    let upper = name.action.to_uppercase();
    assert_eq!(
        search_hits(&rows, &lower),
        search_hits(&rows, &upper),
        "the search does not care about the case"
    );
    assert!(
        search_hits(&rows, &upper)
            .iter()
            .any(|index| rows[*index].action == name.action),
        "the name is found: {}",
        name.action
    );
    // The **keys**.
    let keyed = rows
        .iter()
        .find(|row| {
            row.keys.len() > 3
                && row
                    .keys
                    .chars()
                    .all(|c| !c.is_alphabetic() || c.is_uppercase())
        })
        .expect("a row with keys");
    let hits = search_hits(&rows, &keyed.keys);
    assert!(
        hits.iter().any(|index| rows[*index].keys == keyed.keys),
        "the keys are found: {}",
        keyed.keys
    );
    // The **description** — the reason a row has no key yet.
    let described = rows
        .iter()
        .find(|row| row.description.len() > 8)
        .expect("a row with a description");
    let hits = search_hits(&rows, &described.description);
    assert!(
        hits.iter()
            .any(|index| rows[*index].description == described.description),
        "the description is found: {}",
        described.description
    );
}

/// An empty search shows **every** row — the search is a filter, and not a
/// list.
#[test]
fn an_empty_search_shows_every_row() {
    let rows = rows();
    assert!(
        search_hits(&rows, "").is_empty(),
        "an empty query filters nothing away"
    );
    assert!(
        search_hits(&rows, "   ").is_empty(),
        "a query of spaces is an empty query"
    );
    // And the page's own list is every row.
    let page = emuterra_ui::help_page::HelpPage::new();
    assert_eq!(
        page.shown_rows(&rows).len(),
        rows.len(),
        "the page shows every row when nothing was typed"
    );
}

/// The **About facts** are **not** here.
///
/// They have **one** home — the Settings page's About category — and the
/// Help page **links** to it. A page that showed a second copy would be two
/// homes for one fact.
#[test]
fn the_about_facts_are_not_here() {
    let facts = emuterra_ui::help::about_facts(
        &emuterra_session::Settings::default(),
        &emuterra_session::paths::Paths::resolve(),
    );
    assert!(!facts.is_empty(), "the facts are there: {facts:?}");
    let page = text().to_lowercase();
    for fact in &facts {
        let value = fact.value.to_lowercase();
        // A **number** or a **path** is too short to be searched for by its
        // own text — the licence's name is the one that matters here.
        if value.len() < 8 {
            continue;
        }
        assert!(
            !page.contains(&value),
            "the page carries a copy of the About fact {:?}: {value}",
            fact.label
        );
    }
    // And the page **links** to where the facts are: the link is the page's
    // own foot, and it is not a row of the table.
    let link = emuterra_ui::chrome::help_page_about_label().to_lowercase();
    assert!(
        link.contains("about"),
        "the link names the way to the facts: {link}"
    );
    assert!(
        link.contains("version"),
        "and it says what the facts are: {link}"
    );
}

/// The key that opens the Help page opens the **page**, and the page is a
/// **tab** — not a panel over the terminal.
///
/// The Help **panel** was a floating sheet: it took the keyboard, the
/// terminal behind it stopped, and it was thrown away when it closed. The
/// page is a **tab** in the strip, the terminal behind it keeps running, and
/// every key the page does not want reaches it.
#[test]
fn the_help_key_opens_the_page_and_not_a_panel() {
    let mut app = an_app();
    assert_eq!(
        app.press(named(winit::keyboard::NamedKey::F1)),
        Some(emuterra_ui::app::Action::ShowHelp),
        "F1 is the help chord"
    );
    app.apply(emuterra_ui::app::Action::ShowHelp);
    assert!(app.help_page_is_shown(), "F1 opens the Help page");
    assert!(
        !app.modal_is_open(),
        "and it is not a panel over the terminal: a page is a tab"
    );
}

/// The search reaches a row by the **section's** name.
///
/// The copy mode's rows say *move one character or one word*, and a person
/// who remembers *copy mode* typed **"copy"** — a word that is in the
/// heading and in no row of its own. Without the section in the search, the
/// seventeen rows of the section it names would be unreachable by its name.
#[test]
fn the_search_reaches_a_section_by_its_name() {
    let rows = rows();
    let hits = search_hits(&rows, "copy mode");
    assert!(!hits.is_empty(), "the copy mode's rows are found");
    let copy = emuterra_ui::help_page::COPY_MODE_SECTION;
    assert!(
        hits.iter().all(|index| rows[*index].section == copy),
        "and the hits are the copy mode's rows: {hits:?}"
    );
}

/// The table is **longer than a screen**, and the page **scrolls**.
///
/// Fifty rows in four sections, and a terminal band holds a few dozen lines.
/// A page that cannot scroll would show a table that stops for no visible
/// reason — and half the copy mode's keys would be nowhere to be found.
#[test]
fn the_table_is_longer_than_a_screen_and_the_page_scrolls() {
    let rows = rows();
    let mut page = emuterra_ui::help_page::HelpPage::new();
    let lines = page.lines(&rows);
    assert!(
        lines.len() > 40,
        "the table has {} lines: it is longer than a screen",
        lines.len()
    );
    assert_eq!(page.scroll(), 0, "the page starts at the top");

    assert!(page.scroll_by(lines.len(), 10), "the page scrolls down");
    assert_eq!(page.scroll(), 10, "and the scroll is the model's");

    assert!(page.scroll_by(lines.len(), -10), "and back up");
    assert_eq!(page.scroll(), 0, "to the top");

    page.scroll_by(lines.len(), 10_000);
    assert_eq!(
        page.scroll(),
        lines.len() - 1,
        "and it cannot scroll past the last line"
    );
}

/// The **selection** is brought on screen.
///
/// A selection that is not on screen is a selection nobody can see.
#[test]
fn the_selection_is_brought_on_screen() {
    let rows = rows();
    let mut page = emuterra_ui::help_page::HelpPage::new();
    let lines = page.lines(&rows);
    let visible = 10;
    let last = rows.len() - 1;
    page.select(last);
    assert!(
        page.reveal(&lines, visible),
        "the page scrolled to the selection"
    );
    let position = lines
        .iter()
        .position(|line| *line == emuterra_ui::help_page::HelpLine::Row(last))
        .expect("the row is a line of the table");
    assert!(
        position >= page.scroll() && position < page.scroll() + visible,
        "the selection is on screen: {position} in {}..{}",
        page.scroll(),
        page.scroll() + visible
    );
}

/// The page's **own** keys are the page's — and the shell's keys are the
/// shell's.
///
/// A page is not a keyboard trap, and the terminal behind it is still
/// running.
#[test]
fn the_pages_own_keys_are_the_pages_and_not_the_shells() {
    let mut app = an_app();
    app.show_help_page();
    assert!(app.help_page_is_shown(), "the page is showing");

    // A letter goes into the **search**: the field owns every key while it
    // has the caret.
    app.press(typed('n'));
    assert_eq!(
        app.help_page_model().expect("the page").query.value(),
        "n",
        "the letter went into the search"
    );
    assert!(
        app.press(typed('e')).is_none(),
        "and it did not go to the shell as a byte"
    );

    // `Esc` **leaves the field**: the query goes and the focus goes to the
    // rows — the Settings page's rule, and the same rule for the same
    // reason. The page **stays**, because a page is a tab and the tab behind
    // it is still running.
    app.press(named(winit::keyboard::NamedKey::Escape));
    assert!(app.help_page_is_shown(), "the page is still showing");
    let page = app.help_page_model().expect("the page");
    assert_eq!(page.query.value(), "", "the query went");
    assert_eq!(
        page.focus,
        emuterra_ui::help_page::HelpRegion::Rows,
        "and the focus left the field"
    );
    assert!(
        matches!(
            app.press(typed('l')),
            Some(emuterra_ui::app::Action::Write(_))
        ),
        "so a letter reaches the shell again"
    );

    // And a second `Esc` gives the keyboard back to the shell altogether.
    app.press(named(winit::keyboard::NamedKey::Escape));
    assert_eq!(
        app.focus(),
        emuterra_ui::app::Focus::Terminal,
        "the shell has the keyboard back"
    );
}

/// The hits keep the **table's order** — the page does not re-sort the
/// bindings.
///
/// A search that re-sorted would break the table's own order, and the table's
/// order is the **plan's** order: a person who knows where *New tab* is would
/// look for it in the same place.
#[test]
fn the_hits_keep_the_tables_order() {
    let rows = rows();
    let hits = search_hits(&rows, "tab");
    assert!(hits.len() > 1, "the word finds more than one row: {hits:?}");
    let mut sorted = hits.clone();
    sorted.sort_unstable();
    assert_eq!(
        hits, sorted,
        "the hits are in the table's own order and not sorted by the search"
    );
}

/// `Enter` on a hit **selects** that binding.
///
/// A search that finds the row but does not take the person there is half a
/// feature.
#[test]
fn enter_selects_the_first_hit() {
    let rows = rows();
    let mut page = emuterra_ui::help_page::HelpPage::new();
    page.set_query("new tab", &rows);
    let hits = search_hits(&rows, "new tab");
    assert!(!hits.is_empty(), "the query finds a row");
    assert!(
        page.jump_to_hit(&rows),
        "the jump found the hit and moved the selection"
    );
    assert_eq!(
        page.selected(),
        Some(hits[0]),
        "the selection is the first hit, in the table's order"
    );
}

/// A search with **no hits** says so, and **keeps the previous selection**.
///
/// Nothing is shown, so nothing was lost: the selection is still there when
/// the person fixes the typo. A page that threw the selection away on every
/// keystroke would lose the person's place in the table for the sake of a
/// search that found nothing.
#[test]
fn a_search_with_no_hits_keeps_the_previous_selection() {
    let rows = rows();
    let mut page = emuterra_ui::help_page::HelpPage::new();
    page.select(3);
    assert_eq!(page.selected(), Some(3), "a row is chosen");

    page.set_query("zzzz nothing matches this", &rows);
    assert!(page.shown_rows(&rows).is_empty(), "the page shows nothing");
    assert_eq!(
        page.selected(),
        Some(3),
        "and the selection is kept: nothing was shown, so nothing was lost"
    );
}

/// A query that **shows** rows clears the selection — the row it named is not
/// among them any more.
#[test]
fn a_query_that_shows_rows_clears_the_selection() {
    let rows = rows();
    let mut page = emuterra_ui::help_page::HelpPage::new();
    page.select(3);
    page.set_query("new tab", &rows);
    assert_eq!(
        page.selected(),
        None,
        "the selection named a row the query filtered away: a selection of a row \
         nobody can see is a selection of nothing"
    );
}

/// The **search field** takes the printable keys, and `Esc` leaves it.
#[test]
fn the_search_field_takes_the_printable_keys_and_esc_leaves_it() {
    let mut app = an_app();
    app.show_help_page();

    app.press(typed('n'));
    app.press(typed('e'));
    assert_eq!(
        app.help_page_model().expect("the page").query.value(),
        "ne",
        "the letters went into the search"
    );

    // The **backspace** is the field's own: a search a person cannot correct
    // is a search they have to start again.
    app.press(backspace());
    assert_eq!(
        app.help_page_model().expect("the page").query.value(),
        "n",
        "the backspace took the last character"
    );

    // And `Esc` leaves the field — the query goes and the focus goes to the
    // rows.
    app.press(named(winit::keyboard::NamedKey::Escape));
    let page = app.help_page_model().expect("the page");
    assert_eq!(page.query.value(), "", "the query went");
    assert_eq!(
        page.focus,
        emuterra_ui::help_page::HelpRegion::Rows,
        "and the focus left the field"
    );
}

/// The page's rows are the **panel's** rows — the same words, the same
/// order — so a person who read the help in an older build reads the same
/// thing now.
#[test]
fn the_rows_are_the_panel_rows() {
    let lines = binding_lines(&bindings());
    assert!(
        lines.len() > 20,
        "the help has a table in it: {} lines",
        lines.len()
    );
    // The headings are in the lines, and the rows are under them.
    assert!(
        lines.iter().any(|line| line.contains("Keyboard")),
        "the keyboard's heading is there: {lines:?}"
    );
    assert!(
        lines.iter().any(|line| line.contains("Mouse")),
        "the mouse's heading is there: {lines:?}"
    );
}
