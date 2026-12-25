//! The **first-run steps** on the Home tab, and the **empty states**.
//!
//! ## What is claimed here
//!
//! * the steps are there on a **first run** and **gone after** — and "after" is
//!   a **setting on disk**, not a flag in a process, because the window is
//!   closed and opened again;
//! * each step's action opens **the surface it names** — the import checklist,
//!   the Settings page and its About category;
//! * every empty state — no hosts, no tunnels, no macros — says **what the
//!   panel is for** and offers **the action that fills it**, or says why
//!   it does not.
//!
//! ## Why the clicks are made through the window's own hit map
//!
//! Because a step that is drawn at one place and clicked at another is a step
//! that does nothing, and no screenshot shows it. The coordinates come from
//! [`emuterra_ui::chrome::HitMap`], which is the window's single source of its
//! own geometry.

use emuterra_ui::chrome::{Hit, SideTab};
use emuterra_ui::onboarding::{OnboardingAction, ONBOARDING_STEPS};

/// The size the tests lay the window out in.
const SIZE: (u32, u32) = (900, 700);

// ── the steps themselves ──────────────────────────────────────────────────────

/// The steps are there on a **first run**.
#[test]
fn a_first_run_has_the_three_steps() {
    let steps = emuterra_ui::onboarding::steps(&emuterra_session::Settings::default(), true);
    assert_eq!(
        steps.len(),
        3,
        "a first run shows the three steps: {steps:?}"
    );
    assert_eq!(
        steps.iter().map(|s| s.action).collect::<Vec<_>>(),
        vec![
            OnboardingAction::ImportHosts,
            OnboardingAction::Connect,
            OnboardingAction::FindFiles,
        ],
        "and they are the three steps, in order"
    );
}

/// And they are **gone after** — and "after" is a setting, so the claim is made
/// on the file.
#[test]
fn the_steps_are_gone_after_the_setting_says_so() {
    let mut settings = emuterra_session::Settings::default();
    settings
        .set("ui.onboarding_do_not_show", "true")
        .expect("the key is in the schema");
    let steps = emuterra_ui::onboarding::steps(&settings, true);
    assert!(
        steps.is_empty(),
        "a person who has been through the first run is shown nothing: {steps:?}"
    );
}

#[test]
fn automatic_first_run_requires_no_settings_file_and_no_bookmarks() {
    use emuterra_ui::onboarding::automatic_first_run;

    assert!(automatic_first_run(false, false, false));
    assert!(!automatic_first_run(true, false, false));
    assert!(!automatic_first_run(false, true, false));
    assert!(automatic_first_run(true, true, true));
    assert!(
        emuterra_ui::onboarding::steps(&emuterra_session::Settings::default(), false).is_empty(),
        "an established installation is never shown the guide automatically"
    );
}

#[test]
fn completed_steps_are_removed_individually() {
    let mut settings = emuterra_session::Settings::default();
    settings
        .set("ui.onboarding_import_hosts_done", "true")
        .expect("the per-step key is in the schema");
    let steps = emuterra_ui::onboarding::steps(&settings, true);
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0].action, OnboardingAction::Connect);
    assert_eq!(steps[1].action, OnboardingAction::FindFiles);
}

/// Every step **names** its action, and the action's words are the words on the
/// button that opens the panel.
#[test]
fn every_step_names_what_it_does() {
    for step in ONBOARDING_STEPS {
        assert!(
            !step.title().trim().is_empty(),
            "a step with no title says nothing: {step:?}"
        );
        assert!(
            !step.button().trim().is_empty(),
            "a step with no button label has no way in: {step:?}"
        );
    }
}

// ── the steps in the window ───────────────────────────────────────────────────

/// A window on the Home tab, with the first-run steps, and nothing else.
fn a_window_with_the_steps() -> emuterra_ui::TerminalApp {
    let s = emuterra_session::Settings::default();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_ui::TerminalApp::with_session(
        "emuterra",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&s),
    )
    .with_tree(Vec::new(), "hosts".to_string())
    .with_onboarding(emuterra_ui::onboarding::steps(&s, true))
    .with_host_source(a_host_source())
}

/// The window's **host source**, so the import checklist has something to list.
///
/// The store is a [`emuterra_secrets::MemoryStore`] and never the OS keyring: a
/// test that wrote a secret into the real keyring would be a test that changes
/// the world.
fn a_host_source() -> emuterra_ui::host_details_dialog::HostSource {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let config = dir.path().join("config");
    // The names are **not** the demo config's (`web-1`, `db-1`, `PROD`): the
    // guard `no_real_hosts.rs` reads the config named by `EMUTERRA_SSH_CONFIG`
    // and reports every name of it that is committed, so a fixture that reused
    // them would add findings to a guard that is about somebody's *own* hosts.
    std::fs::write(
        &config,
        "Host box-1\n  HostName 192.0.2.201\n  User deploy\nHost box-2\n  \
         HostName 192.0.2.202\n",
    )
    .expect("the config");
    emuterra_ui::host_details_dialog::HostSource {
        ssh_config: config,
        bookmarks: dir.path().join("bookmarks.toml"),
        settings_path: Some(dir.path().join("settings.toml")),
        store: std::sync::Arc::new(emuterra_secrets::MemoryStore::new()),
        agent: None,
        reveal_s: 30,
        clipboard_clear_s: 30,
        clock: std::sync::Arc::new(emuterra_ui::host_details_dialog::SystemClock::new()),
    }
}

/// Puts the window on the **Home tab**.
///
/// The window opens on the pane it started, and the Home tab is the tab in front
/// of it — so the steps are not on screen until the Home tab is shown. The tab
/// is **clicked**, through the window's own hit map, for the reason every other
/// click in this file is: a coordinate written out here would be a claim about
/// where a thing is rather than a claim about what it does.
fn go_home(app: &mut emuterra_ui::TerminalApp) {
    let map = app.refresh_hits(SIZE);
    let home = map
        .tabs
        .iter()
        .find(|s| s.hit == Hit::Tab(0))
        .expect("the window has a Home tab");
    let (x, y) = (
        home.band.x + home.band.w * 0.5,
        home.band.y + home.band.h * 0.5,
    );
    app.click_at(x, y);
    assert_eq!(app.active_tab(), 0, "the Home tab is the one being shown");
}

/// Where a first-run step is, from the window's own hit map.
fn step_centre(app: &mut emuterra_ui::TerminalApp, index: usize) -> (f32, f32) {
    go_home(app);
    let map = app.refresh_hits(SIZE);
    let spot = map
        .home_steps
        .iter()
        .find(|s| s.hit == Hit::HomeStep(index))
        .unwrap_or_else(|| panic!("the window has no first-run step {index}"));
    (
        spot.band.x + spot.band.w * 0.5,
        spot.band.y + spot.band.h * 0.5,
    )
}

/// The three steps are **drawn** on the Home tab, and each is a target of its
/// own.
#[test]
fn the_steps_are_drawn_on_the_home_tab_and_are_clickable() {
    let mut app = a_window_with_the_steps();
    go_home(&mut app);
    let map = app.refresh_hits(SIZE);
    assert_eq!(
        map.home_steps.len(),
        3,
        "the Home page has three step targets: {:?}",
        map.home_steps
    );
    assert!(
        map.home_skip.is_some(),
        "and a way to skip them, which is the only way out for a person who does \
         not want them"
    );
}

/// Each step's action opens **the panel it names**.
#[test]
fn each_step_opens_the_panel_it_names() {
    // 1. the host manager, with SSH config import, external import and Add.
    let mut app = a_window_with_the_steps();
    let (x, y) = step_centre(&mut app, 0);
    assert_eq!(
        app.click_at(x, y),
        Hit::HomeStep(0),
        "the click hits the step"
    );
    assert!(
        app.manager_is_open(),
        "the first step opens the host manager; the note says: {}",
        app.note()
    );
    assert_eq!(
        app.onboarding_steps().len(),
        2,
        "opening the action marks its row Done"
    );

    // 2. The settings **page** — where `terminal.font_size` lives.
    let mut app = a_window_with_the_steps();
    let (x, y) = step_centre(&mut app, 1);
    assert_eq!(
        app.click_at(x, y),
        Hit::HomeStep(1),
        "the click hits the step"
    );
    assert!(
        app.connect_dialog_is_open(),
        "the second step opens Connect; the note says: {}",
        app.note()
    );
    assert_eq!(
        app.onboarding_steps().len(),
        2,
        "opening the action marks its row Done"
    );

    // 3. The About category — the page's one home for the files the window reads
    //    and writes.
    let mut app = a_window_with_the_steps();
    let (x, y) = step_centre(&mut app, 2);
    assert_eq!(
        app.click_at(x, y),
        Hit::HomeStep(2),
        "the click hits the step"
    );
    assert_eq!(
        app.side_tab(),
        SideTab::Sftp,
        "the third step opens the SFTP pane"
    );
    assert_eq!(
        app.onboarding_steps().len(),
        2,
        "opening the action marks its row Done"
    );
}

#[test]
fn done_and_skip_are_saved_per_step() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let settings_file = dir.path().join("settings.toml");
    let mut app = a_window_with_the_steps().with_settings_path(settings_file.clone());
    go_home(&mut app);
    assert!(
        app.finish_onboarding_step(0),
        "completion persists without a Done link"
    );
    assert_eq!(app.onboarding_steps().len(), 2);
    let after = emuterra_session::Settings::load(&settings_file).expect("the settings read");
    assert!(after.bool_or_default("ui.onboarding_import_hosts_done"));

    let skip = app.refresh_hits(SIZE).home_step_skip[0].band;
    assert_eq!(
        app.click_at(skip.x + skip.w * 0.5, skip.y + skip.h * 0.5),
        Hit::HomeStepSkip(1)
    );
    let after = emuterra_session::Settings::load(&settings_file).expect("the updated settings");
    assert!(after.bool_or_default("ui.onboarding_connect_done"));
}

/// The steps are **gone** once the person skips them, and the fact is written to
/// the settings file — so they do not come back at the next start.
#[test]
fn skipping_the_steps_writes_the_setting_and_ends_them() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let settings_file = dir.path().join("settings.toml");
    let mut app = a_window_with_the_steps().with_settings_path(settings_file.clone());

    go_home(&mut app);
    let map = app.refresh_hits(SIZE);
    let skip = map.home_skip.expect("the way to skip them");
    let (x, y) = (
        skip.band.x + skip.band.w * 0.5,
        skip.band.y + skip.band.h * 0.5,
    );
    assert_eq!(
        app.click_at(x, y),
        Hit::HomeSkip,
        "the click hits the skip line"
    );

    assert!(
        app.onboarding_steps().is_empty(),
        "the steps are gone from the window"
    );
    let after = emuterra_session::Settings::load(&settings_file).expect("the settings read");
    assert!(
        after.bool_or_default("ui.onboarding_do_not_show"),
        "and the choice is on disk, so automatic display is suppressed"
    );
}

#[test]
fn help_menu_can_restore_the_first_run_guide() {
    let mut app = a_window_with_the_steps();
    app.finish_onboarding_step(0);
    assert_eq!(app.onboarding_steps().len(), 2);
    app.finish_onboarding();
    assert!(app.onboarding_steps().is_empty());
    assert!(app.run_chrome_action_value(
        "Getting started",
        emuterra_ui::chrome::ChromeAction::ShowOnboarding
    ));
    assert_eq!(app.onboarding_steps().len(), 3);
    assert_eq!(
        app.onboarding_steps()[0].action,
        OnboardingAction::ImportHosts
    );
}

// ── the empty states ─────────────────────────────────────────────────────────

/// Every empty state says **what the panel is for**, and offers **the action
/// that fills it** — or says why there is none.
#[test]
fn every_empty_state_has_a_sentence_and_an_action_or_the_phase() {
    for t in [
        SideTab::Tools,
        SideTab::Macros,
        SideTab::Sftp,
        SideTab::Sessions,
    ] {
        // The Sessions tab is empty only when the tree is; the **Tools** tab
        // is empty only when the panel has no tunnels; and the other two are
        // empty whatever the tree holds.
        let rows = if t == SideTab::Sessions { 0 } else { 3 };
        let tunnel_rows = 0;
        // The **Macros** tab is empty only when the panel has no macros,
        // like the *Tools* tab and its tunnels.
        let macro_rows = 0;
        let state = emuterra_ui::chrome::sidebar_empty_state(t, rows, tunnel_rows, macro_rows)
            .unwrap_or_else(|| panic!("{t:?} has no empty state"));
        assert!(
            !state.sentence.trim().is_empty(),
            "{t:?} says nothing about what it is for"
        );
        assert!(
            state.action.is_some() || state.phase.is_some(),
            "{t:?} offers neither an action nor a phase: {state:?}"
        );
        // A panel that does not exist yet has **no** action: a button that lights
        // up and then reports that it does nothing has already told the person it
        // works.
        if state.phase.is_some() {
            assert!(
                state.action.is_none(),
                "{t:?} offers an action it cannot honour: {state:?}"
            );
        }
    }
}

/// The **Sessions** tab with hosts in the tree is **not** empty — a person with
/// hosts is not told they have none.
#[test]
fn a_sidebar_with_hosts_is_not_empty() {
    assert!(
        emuterra_ui::chrome::sidebar_empty_state(SideTab::Sessions, 3, 0, 0).is_none(),
        "a tree with three rows is not an empty panel"
    );
}

/// The sidebar's empty state offers the **import checklist**, and the sentence
/// says what the panel is for.
#[test]
fn the_empty_sidbar_offers_the_import_checklist() {
    let state = emuterra_ui::chrome::sessions_empty_state();
    assert!(
        state.sentence.contains("hosts"),
        "the sentence says what the panel is for: {}",
        state.sentence
    );
    assert_eq!(
        state.action.as_deref(),
        Some("Import from SSH config…"),
        "and the action is the import checklist — the one thing that fills it"
    );
}

/// The empty sidebar's action is a **target**: a sentence that names an action
/// nobody can press is advice, not a way in.
#[test]
fn the_empty_sidebars_action_is_clickable() {
    let s = emuterra_session::Settings::default();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let mut app = emuterra_ui::TerminalApp::with_session(
        "emuterra",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&s),
    )
    .with_tree(Vec::new(), "hosts".to_string());

    let map = app.refresh_hits(SIZE);
    let spot = map
        .sidebar_empty
        .as_ref()
        .expect("the empty sidebar's action is a target");
    let (x, y) = (
        spot.band.x + spot.band.w * 0.5,
        spot.band.y + spot.band.h * 0.5,
    );
    assert_eq!(app.click_at(x, y), Hit::SidebarEmpty, "the click hits it");
}

/// The step's action is **one** function, and the three steps name three
/// different panels — so "each step opens the right panel" is a fact about a
/// table and not about three `if`s.
#[test]
fn the_three_steps_name_three_different_actions() {
    let mut seen = Vec::new();
    for step in ONBOARDING_STEPS {
        assert!(
            !seen.contains(&step.action),
            "two steps open the same panel: {step:?}"
        );
        seen.push(step.action);
    }
    assert_eq!(seen.len(), 3, "three steps, three panels");
}
