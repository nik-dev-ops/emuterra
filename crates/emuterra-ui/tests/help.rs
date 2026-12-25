//! The About facts' **one home**.
//!
//! The facts used to be `help::about_rows`' modal rows, read as lines by
//! `about_lines`, and the window's About panel drew the same rows. This file asks
//! the claims the move makes:
//!
//! 1. the facts are **structured** — a label, a value and a section — and
//!    `about_lines` reads that same list, so the two readers cannot drift;
//! 2. the About **category** draws them, and the About **panel** does not show
//!    them a second time: every door opens the page's category;
//! 3. the notices fact is the **shared finder's** answer — the one
//!    `emt licenses` calls — including its refusal when the file is not
//!    there;
//! 4. the build's own facts are the build's: the version and every file's path
//!    come from the caller's `Settings`/`Paths`, not from a table here.

use emuterra_session::Settings;
use emuterra_ui::chrome::{Band, ChromeConfig, Measurer};
use emuterra_ui::help::{about_facts, about_lines, AboutFact, AboutSection};

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn a_paths() -> emuterra_session::paths::Paths {
    emuterra_session::paths::Paths {
        config: "/cfg".into(),
        data: "/data".into(),
        cache: "/cache".into(),
        portable_base: None,
    }
}

fn a_window() -> emuterra_ui::app::TerminalApp {
    let settings = Settings::default();
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_ui::app::TerminalApp::new(
        "about-facts",
        std::ffi::OsString::from("/bin/sh"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    )
    .with_about(&settings, &a_paths())
}

/// The fact with `label`, or a failure that names what the list did hold.
fn fact<'a>(facts: &'a [AboutFact], label: &str) -> &'a AboutFact {
    facts
        .iter()
        .find(|fact| fact.label == label)
        .unwrap_or_else(|| {
            panic!(
                "the About facts have no `{label}`: {:?}",
                facts.iter().map(|f| &f.label).collect::<Vec<_>>()
            )
        })
}

#[test]
fn the_facts_are_structured_and_the_lines_read_the_same_list() {
    let settings = Settings::default();
    let paths = a_paths();
    let facts = about_facts(&settings, &paths);
    let lines = about_lines(&settings, &paths).join("\n");

    // Two sections, and every fact names one of them.
    assert!(facts.iter().any(|f| f.section == AboutSection::Build));
    assert!(facts
        .iter()
        .any(|f| f.section == AboutSection::AsConfigured));
    for fact in &facts {
        assert!(
            !fact.label.trim().is_empty() && !fact.value.trim().is_empty(),
            "a fact with no label or no value is not a fact: {fact:?}"
        );
        assert!(
            lines.contains(&fact.label) && lines.contains(&fact.value),
            "`{}` / `{}` is not in `about_lines`, so the two readers have drifted:\n{lines}",
            fact.label,
            fact.value
        );
    }
    // The section headings are drawn from the facts' own section type, not from a
    // second table of headings.
    for section in [AboutSection::Build, AboutSection::AsConfigured] {
        assert!(
            lines.contains(&section.title()),
            "the `{section:?}` heading is missing from:\n{lines}"
        );
    }
}

#[test]
fn the_builds_facts_name_the_version_and_every_file_the_window_uses() {
    let settings = Settings::default();
    let paths = a_paths();
    let facts = about_facts(&settings, &paths);

    assert_eq!(
        fact(
            &facts,
            &emuterra_session::tr!("settings-page.about-version")
        )
        .value,
        env!("CARGO_PKG_VERSION"),
        "the version is what an About page is for"
    );
    assert_eq!(
        fact(
            &facts,
            &emuterra_session::tr!("settings-page.about-settings")
        )
        .value,
        paths.settings_file().display().to_string()
    );
    assert_eq!(
        fact(
            &facts,
            &emuterra_session::tr!("settings-page.about-ssh-config")
        )
        .value,
        paths.ssh_config_file().display().to_string()
    );
    assert_eq!(
        fact(
            &facts,
            &emuterra_session::tr!("settings-page.about-bookmarks")
        )
        .value,
        paths.bookmarks_file().display().to_string()
    );
    // The **as configured** half is the settings the caller handed over.
    assert_eq!(
        fact(&facts, &emuterra_session::tr!("settings-page.about-theme")).value,
        settings.str_or_default("ui.theme")
    );
    let terminal = fact(
        &facts,
        &emuterra_session::tr!("settings-page.about-terminal-font"),
    );
    assert!(
        terminal.value.contains("Consolas"),
        "an empty family means the bundled face, and printing nothing would say \
         the window draws no text or names the wrong configured family: {}",
        terminal.value
    );
}

/// **The notices and the licences are the shared finder's answer**: the same function `emt licenses` calls, including its
/// refusal.
#[test]
fn the_notices_are_the_shared_finders_answer() {
    let facts = about_facts(&Settings::default(), &a_paths());
    let notices = fact(
        &facts,
        &emuterra_session::tr!("settings-page.about-notices"),
    );
    let label = notices.label.to_lowercase();
    assert!(
        label.contains("notice") && label.contains("licens"),
        "the one fact names both the notices and the licences, because they are \
         the same file: {label}"
    );

    let expected = match emuterra_session::paths::find_notices_for_window() {
        Ok(found) => format!(
            "{} ({} crates, {} assets)",
            found.path.display(),
            found.crates,
            found.assets
        ),
        Err(_) => emuterra_session::tr!("help.notices-missing"),
    };
    assert_eq!(
        notices.value, expected,
        "the notices fact is not `find_notices`' answer, so the page and \
         `emt licenses` can name different files"
    );
}

#[test]
fn the_about_view_is_the_help_pages_lines_of_facts() {
    let settings = Settings::default();
    let facts = about_facts(&settings, &a_paths());
    let mut page = emuterra_ui::help_page::HelpPage::new();
    page.set_about(facts.clone());
    page.set_about_open(true);
    let view = page.view(Vec::new());
    assert!(view.about_open, "the view says it shows the facts");

    let cfg = ChromeConfig::from_settings(&settings);
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    let band = Band {
        x: 0.0,
        y: 0.0,
        w: 1200.0,
        h: 800.0,
    };
    let layout = emuterra_ui::chrome::help_page_layout(band, &cfg, &m, &view);
    let headings = layout
        .lines
        .iter()
        .filter(|(line, _)| matches!(line, emuterra_ui::help_page::HelpLine::AboutHeading(_)))
        .count();
    let rows = layout
        .lines
        .iter()
        .filter(|(line, _)| matches!(line, emuterra_ui::help_page::HelpLine::AboutFact(_)))
        .count();
    assert_eq!(headings, 2, "the two sections have one heading each");
    assert_eq!(rows, facts.len(), "one measured line per fact");
    for (_, line) in &layout.lines {
        assert!(
            line.y >= layout.rows.y && line.y + line.h <= layout.rows.y + layout.rows.h + 0.01,
            "a line is outside the rows band: {line:?}"
        );
    }
}

/// **The About panel is gone and every door opens the Help page's About
/// view**: the same facts in two places were two homes, and the Settings page
/// is no longer one of them.
#[test]
fn the_about_panel_does_not_show_the_facts_a_second_time() {
    let mut app = a_window();
    assert!(app.show_about(), "the About door opens the Help page");
    assert!(
        app.help_page_is_shown() && app.help_about_open(),
        "the door opens the Help page on its About view, the facts' home"
    );
    assert!(
        !app.settings_page_is_shown(),
        "the Settings page is not the home of the facts any more"
    );
    assert!(
        !app.modal_is_open(),
        "the retired About panel is not drawn over the page"
    );
    assert_eq!(
        app.about_facts(),
        about_facts(&Settings::default(), &a_paths()).as_slice(),
        "the page holds the one structured list, not a second copy of the rows"
    );
}

/// The frame the window paints carries the facts' words — the wiring and the
/// painter, not the model alone.
#[test]
fn the_painted_page_carries_the_facts_words() {
    let mut app = a_window();
    assert!(app.show_about(), "the Help page opened on About");
    let frame = app.paint_frame((1400, 900));
    let drawn: Vec<String> = frame
        .labels
        .iter()
        .map(|label| label.text.clone())
        .collect();
    for fact in about_facts(&Settings::default(), &a_paths()) {
        assert!(
            drawn.iter().any(|text| text == &fact.label),
            "the frame does not draw the fact `{}`: {drawn:?}",
            fact.label
        );
    }
    assert!(
        drawn.iter().any(|text| text == env!("CARGO_PKG_VERSION")),
        "the frame does not draw the version: {drawn:?}"
    );
    assert!(
        drawn
            .iter()
            .any(|text| text == &emuterra_ui::chrome::help_page_shortcuts_label()),
        "the foot link back to the shortcuts is drawn: {drawn:?}"
    );
}

/// **No raw OS error on the About page.** An unpackaged build has no notices
/// file beside the program; the window finds the checkout's file, and when
/// nothing is found it says a sentence — never `No such file (os error 2)`.
#[test]
fn the_notices_row_never_shows_a_raw_os_error_and_a_dev_build_finds_the_file() {
    let facts = about_facts(&Settings::default(), &a_paths());
    let notices = fact(
        &facts,
        &emuterra_session::tr!("settings-page.about-notices"),
    );
    assert!(
        !notices.value.contains("os error") && !notices.value.contains("No such file"),
        "a raw error on the page: {}",
        notices.value
    );
    // The walk up to the checkout only applies when this test program runs from `target/`
    // inside the checkout; `ci/win-test.sh` stages the programs in `%TEMP%`, outside it.
    let workspace = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("the workspace root")
        .to_path_buf();
    let in_checkout = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.canonicalize().ok())
        .zip(workspace.canonicalize().ok())
        .is_some_and(|(exe, root)| exe.starts_with(root));
    if in_checkout {
        assert!(
            notices.value.contains("crates"),
            "the dev build runs from target/ inside the checkout, which holds the \
             notices file: {}",
            notices.value
        );
    }
}

/// **The header matches the section.** On the About view the search line says
/// what the page shows, not "Search the keys and the mouse".
#[test]
fn the_about_view_header_names_the_section() {
    assert_ne!(
        emuterra_ui::chrome::help_page_about_header(),
        emuterra_ui::chrome::help_page_search_placeholder()
    );
    assert!(
        !emuterra_ui::chrome::help_page_about_header()
            .to_lowercase()
            .contains("search"),
        "the facts are not searched"
    );
}
