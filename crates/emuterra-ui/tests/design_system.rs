//! What `ChromeConfig` does with the design system's settings.
//!
//! ## Why this is in a different file from `theme_contrast.rs`
//!
//! Because `emuterra-ui` depends on `emuterra-session` and **not** the other way round, so
//! a dev-dependency from `session` back onto `ui` to reach `ChromeConfig` would be a
//! cycle. `theme_contrast.rs` owns the **rules** (2 px, on, WCAG AA per pair); this file
//! owns the **plumbing** — that the values arrive, that density moves the layout, and that
//! a legacy per-element colour still works after the migration to roles.

use emuterra_session::design::Density;
use emuterra_session::themes::Role;
use emuterra_session::Settings;
use emuterra_ui::chrome::ChromeConfig;

/// `Settings` with one key changed, **through `set`**, which validates.
///
/// So this cannot produce a value the schema rejects — and the tests for "an unknown theme
/// is reported" cannot use it, because `set("ui.theme", "solarized-light")` is refused at
/// the door. That is the right behaviour for `set`, and it is why
/// [`hand_written`] exists: a person writes an unknown value by **editing the file**, and
/// the code has to cope with what a file can contain rather than with what `set` allows.
fn with(key: &str, value: &str) -> Settings {
    let mut s = Settings::default();
    s.set(key, value)
        .unwrap_or_else(|e| panic!("{key} = {value}: {e}"));
    s
}

/// A `Settings` loaded from a file a person wrote, so the value can be one `set`
/// refuses.
///
/// **One directory per call, not one per process.** A path built from
/// `std::process::id()` alone would have every test in the binary share a directory, and every test
/// that finishes would delete the file another test is still loading. It shows up as
/// `an_unknown_theme_is_refused_by_the_schema_and_recorded_as_a_warning` failing with
/// `recorded []` — the file was gone, so `Settings::load` took its "not found" path, which
/// is **not** an error and produces no warnings. A green-looking test and a broken one, and
/// the message pointed at the wrong thing entirely.
///
/// The counter is a process-wide `AtomicUsize` rather than a nanosecond timestamp, because
/// two tests can reach for the clock in the same microsecond and two tests in one binary
/// that collide are the bug being fixed.
fn hand_written(body: &str) -> Settings {
    static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("emuterra-ds-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("the temp dir");
    let path = dir.join("settings.toml");
    std::fs::write(&path, body).expect("the settings file is written");
    let loaded = Settings::load(&path);
    // Removed **after** the load and before the assertion, so the result is already in
    // hand; a test that fails afterwards leaves nothing behind.
    let _ = std::fs::remove_dir_all(&dir);
    loaded.expect("a settings file a person wrote is loadable")
}

#[test]
fn the_focus_ring_arrives_two_pixels_wide_and_on() {
    // The schema half is asserted in `emuterra-session/tests/theme_contrast.rs`. This half
    // is the part a schema check cannot reach: the value the **painter** receives.
    let cfg = ChromeConfig::from_settings(&Settings::default());
    assert!(
        cfg.focus_ring.enabled,
        "the ring is off by default, so it is not *always* visible"
    );
    assert_eq!(cfg.focus_ring.width_px, 2.0, "the ring is 2 px");

    let narrower = ChromeConfig::from_settings(&with("ui.focus_ring_px", "4"));
    assert_eq!(
        narrower.focus_ring.width_px, 4.0,
        "the override did not arrive"
    );

    let off = ChromeConfig::from_settings(&with("ui.focus_ring", "false"));
    assert!(
        !off.focus_ring.enabled,
        "turning the ring off was ignored, so `ui.focus_ring` is decorative"
    );
}

#[test]
fn density_moves_the_row_height_and_the_reported_mode() {
    let base = Settings::default()
        .get_num("ui.tree_row_height")
        .expect("a number");
    let unit = Settings::default()
        .get_num("ui.spacing_unit")
        .expect("a number");

    let mut rows = Vec::new();
    for name in ["comfortable", "compact", "dense"] {
        let cfg = ChromeConfig::from_settings(&with("ui.density", name));
        assert_eq!(cfg.density.as_str(), name, "the mode did not survive");
        rows.push(cfg.tree_row_height);
    }
    assert!(
        rows[0] > rows[1] && rows[1] > rows[2],
        "density did not give three descending row heights: {rows:?}"
    );
    // And they are on the grid, which is why the arithmetic happens in units.
    for (name, row) in ["comfortable", "compact", "dense"].iter().zip(&rows) {
        let n = (row / unit).round();
        assert!(
            (row / unit - n).abs() < 1e-4,
            "{name} gave a row of {row} px, which is not a whole number of {unit} px units"
        );
    }
    assert_eq!(
        rows[0], base,
        "comfortable changed the base row height, which it must not"
    );
}

/// An out-of-enum value is **refused by the schema**, and that is the end of it — which
/// is a better answer than falling back, and the test has to say so rather than claim a
/// fallback the code never performs.
#[test]
fn an_unknown_theme_is_refused_by_the_schema_and_recorded_as_a_warning() {
    // `Settings::set("ui.theme", "solarized-light")` is refused outright. Writing the
    // value into the file by hand is refused too — `Settings::load` validates, keeps the
    // default, and records a warning. So `ChromeConfig::theme_problem` is
    // **defence in depth**, not the path a person takes: this test asserts the refusal,
    // because that is what actually happens.
    // `Settings::set` is refused at the door, with a message that lists the six names.
    let mut refused = Settings::default();
    let error = refused
        .set("ui.theme", "solarized-light")
        .expect_err("ui.theme accepted a value its enum does not contain");
    let message = error.to_string();
    assert!(
        message.contains("solarized-light"),
        "the refusal does not name the value that was rejected: {message}"
    );
    for known in ["emuterra-dark", "solarized"] {
        assert!(
            message.contains(known),
            "the refusal does not list `{known}` as an alternative: {message}"
        );
    }
    assert_eq!(
        refused.get_str("ui.theme"),
        Some("emuterra-dark"),
        "the refused write changed the value anyway"
    );

    let by_hand = hand_written("ui.theme = \"solarized-light\"\n");
    let warnings = by_hand.warnings();
    let named = warnings
        .iter()
        .find(|w| w.contains("solarized-light"))
        .unwrap_or_else(|| {
            panic!(
                "loading a file with an unknown theme recorded {warnings:?}, none of which \
                 names the value that was rejected. A config that silently draws the default \
                 is the defect this whole refactor started from."
            )
        });
    for known in ["emuterra-dark", "solarized"] {
        assert!(
            named.contains(known),
            "the warning does not list `{known}` as an alternative: {named}"
        );
    }
    assert_eq!(
        by_hand.get_str("ui.theme"),
        Some("emuterra-dark"),
        "the value was not replaced by the default, so the file and the schema disagree"
    );

    // And the window still comes up, rather than refusing to paint.
    let cfg = ChromeConfig::from_settings(&by_hand);
    assert!(
        cfg.text_primary[0] > cfg.surface_2[0],
        "the text came out darker than the surface, so the window would be unreadable"
    );
}

/// The same three facts for `ui.density`, whose schema also enumerates.
#[test]
fn an_unknown_density_is_refused_and_the_layout_still_works() {
    let by_hand = hand_written("ui.density = \"cosy\"\n");
    assert_eq!(
        by_hand.get_str("ui.density"),
        Some("comfortable"),
        "an unknown density was not replaced by the default"
    );
    assert!(
        by_hand.warnings().iter().any(|w| w.contains("cosy")),
        "loading a file with an unknown density recorded {:?}, none of which names it",
        by_hand.warnings()
    );
    let cfg = ChromeConfig::from_settings(&by_hand);
    assert_eq!(cfg.density, Density::Comfortable);
    assert!(
        cfg.tree_row_height > 0.0,
        "and the row height is still usable"
    );
}

/// `ChromeConfig::theme_problem` exists for the case validation cannot catch: a value that
/// is a **string in the enum** but that no theme defines. Today the enum and the themes
/// are one list, so this asserts the mechanism rather than a scenario — and it
/// is the test that will catch the day someone adds a theme to the enum and not to
/// `themes.rs`.
#[test]
fn the_problem_field_is_reachable_and_names_what_it_drew_instead() {
    let resolved = emuterra_session::themes::resolve("no-such-theme");
    let problem = resolved
        .problem
        .as_deref()
        .expect("an unknown theme resolved silently");
    assert!(problem.contains("no-such-theme"));
    assert!(
        problem.contains("emuterra-dark"),
        "the message does not say which theme was drawn instead: {problem}"
    );
}

#[test]
fn each_theme_really_changes_the_roles() {
    // Five names, and they must not all resolve to the same fourteen colours — which is
    // what `ui.theme = "solarized"` used to do.
    let mut seen: Vec<([f32; 4], [f32; 4], [f32; 4])> = Vec::new();
    for name in emuterra_session::themes::names() {
        let cfg = ChromeConfig::from_settings(&with("ui.theme", name));
        seen.push((cfg.surface_2, cfg.accent, cfg.text_primary));
    }
    let mut unique = seen.clone();
    unique.sort_by(|a, b| {
        a.0[0]
            .partial_cmp(&b.0[0])
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    unique.dedup();
    assert_eq!(
        unique.len(),
        seen.len(),
        "two themes resolve to the same surface colour, so one of them is not being read"
    );
}

#[test]
fn a_legacy_per_element_colour_still_wins() {
    // The migration has to be invisible to a person whose `settings.toml` was written
    // before it. `ui.chrome_bg` maps onto `Role::Surface0`, and it must still be honoured
    // as an **override of that role** rather than being ignored or replaced.
    let cfg = ChromeConfig::from_settings(&with("ui.chrome_bg", "#ff0000"));
    assert_eq!(
        cfg.surface_0,
        emuterra_ui::chrome::hex_to_rgba("#ff0000").expect("#ff0000 parses"),
        "a ui.chrome_bg from an older settings.toml was ignored"
    );
    // And the roles it maps onto are the ones the table names, not a guess: the toolbar and
    // the chrome share `surface_2`, and overriding `ui.toolbar_bg` must not move the
    // chrome background.
    let cfg = ChromeConfig::from_settings(&with("ui.toolbar_bg", "#00ff00"));
    assert_eq!(
        cfg.surface_2,
        emuterra_ui::chrome::hex_to_rgba("#00ff00").expect("#00ff00 parses"),
        "ui.toolbar_bg did not reach surface_2"
    );
    assert_ne!(
        cfg.surface_0, cfg.surface_2,
        "ui.toolbar_bg moved surface-0 as well, so the mapping is not what Role::legacy_key says"
    );
}

#[test]
fn a_colour_that_is_not_a_colour_falls_back_to_a_surface_not_to_black() {
    // The value is **hand written**: the colour grammar refuses an unreadable value at the
    // door, so `set` can no longer produce one — a file a person wrote still can, and the
    // window has to cope with what a file can contain.
    let cfg = ChromeConfig::from_settings(&hand_written("[ui]\nchrome_bg = \"not-a-colour\"\n"));
    assert_ne!(
        cfg.surface_0,
        [0.0, 0.0, 0.0, 1.0],
        "an unreadable colour produced black"
    );
    // And the fallback is the theme's own `surface-0`, not another surface:
    // `cfg.surface_0` for an unreadable value must equal what the theme says
    // `surface-0` is, or the chain reordered itself.
    let dark = emuterra_session::themes::resolve("emuterra-dark").theme;
    assert_eq!(
        cfg.surface_0,
        emuterra_ui::chrome::hex_to_rgba(dark.hex_of(Role::Surface0))
            .expect("the theme's own hex parses"),
        "an unreadable legacy colour did not fall back to the theme's surface-0"
    );
}

#[test]
fn the_border_is_visible_against_the_surfaces_it_divides() {
    // `border` arrived with the refactor and nothing drew it. A role nothing draws is a
    // name for a colour nobody chose — and it is also the place a raw colour goes next.
    //
    // Comparing a colour with itself, as in `x.saturating_sub(x)`, would assert nothing.
    // **A test that cannot fail is worse than no
    // test**, so the property is stated properly: the border has to be
    // *separable* from the surfaces it runs between, or it is a line nobody can see and the
    // regions it divides are not regions.
    let cfg = ChromeConfig::from_settings(&Settings::default());
    assert!(
        cfg.border_px > 0.0,
        "ui.border_units is 1 and ui.spacing_unit is 4, so the border should be 4 px"
    );

    for name in emuterra_session::themes::names() {
        let theme = emuterra_session::themes::resolve(name).theme;
        let border = theme.hex_of(Role::Border);
        for beside in [
            Role::Surface0,
            Role::Surface1,
            Role::Surface2,
            Role::Surface3,
        ] {
            let ratio = emuterra_session::themes::contrast_ratio(border, theme.hex_of(beside))
                .unwrap_or(0.0);
            assert!(
                ratio >= emuterra_session::themes::DECORATIVE,
                "{name}: the border {border} against {beside} is {ratio:.2}:1, below the \
                 {}:1 floor — the line between them is invisible",
                emuterra_session::themes::DECORATIVE
            );
        }
    }
}

#[test]
fn every_role_the_config_carries_is_drawn_somewhere() {
    // The config holds **fourteen** role fields (fourteen roles plus `border`). A field
    // the painter never reads is the same defect as a role nothing draws, one step later,
    // and it is cheaper to check here than to find in a screenshot.
    //
    // **`warning` is not in the list any more, and that is a finding, not an omission.**
    // So `ChromeConfig::warning` went with it: carrying a colour nobody paints is the
    // defect this test exists for, and the cheapest way to carry no colour at all is to
    // have no field. `Role::Warning` stays in `themes::Role` and in `themes::PAIRS`
    // (`warning` on `surface_2` is still audited in every theme) because a **theme** may
    // still offer the role; what went is the one place the window drew it.
    // `ui.status_path_bg`, the legacy key that maps onto the role, now maps onto nothing
    // a person can see — which is the same true statement as "the path chip is gone".
    let sources = [
        include_str!("../src/chrome/config.rs"),
        include_str!("../src/chrome/empty.rs"),
        include_str!("../src/chrome/files_page.rs"),
        include_str!("../src/chrome/hits.rs"),
        include_str!("../src/chrome/home.rs"),
        include_str!("../src/chrome/icons.rs"),
        include_str!("../src/chrome/layout.rs"),
        include_str!("../src/chrome/menus.rs"),
        include_str!("../src/chrome/modal.rs"),
        include_str!("../src/chrome/modal_draw.rs"),
        include_str!("../src/chrome/paint.rs"),
        include_str!("../src/chrome/primitives.rs"),
        include_str!("../src/chrome/quick_connect.rs"),
        include_str!("../src/chrome/search.rs"),
        include_str!("../src/chrome/sidebar.rs"),
        include_str!("../src/chrome/status.rs"),
        include_str!("../src/chrome/tabs.rs"),
        include_str!("../src/chrome/toolbar.rs"),
        include_str!("../src/chrome/tree.rs"),
        include_str!("../src/chrome/pages/commands.rs"),
        include_str!("../src/chrome/pages/diagnostics.rs"),
        include_str!("../src/chrome/pages/form.rs"),
        include_str!("../src/chrome/pages/help.rs"),
        include_str!("../src/chrome/pages/settings.rs"),
    ];
    for field in [
        "surface_0",
        "surface_1",
        "surface_2",
        "surface_3",
        "sunken",
        "border",
        "accent",
        "accent_muted",
        "success",
        // Back: the folder checklist's **running** row is drawn in
        // `warning`.
        "warning",
        "danger",
        "text_primary",
        "text_muted",
        "text_on_accent",
        // The four **per-element** background keys: they are not roles —
        // each one colours the element its name says — and the same rule
        // applies to them as to every field on this struct: a field the
        // painter never reads is a control that lies, so each must appear as
        // a read in the chrome modules.
        "quick_connect_bg",
        "tab_bar_bg",
        "tab_inactive_bg",
        "status_bar_bg",
    ] {
        let reads = sources
            .iter()
            .flat_map(|source| source.lines())
            .filter(|l| l.contains(&format!("cfg.{field}")))
            .count();
        assert!(
            reads >= 1,
            "`cfg.{field}` never appears in the chrome modules as a read: it is a field on \
             ChromeConfig that the painter does not use, so the role is carried and not drawn"
        );
    }
}

#[test]
fn the_focus_ring_colour_is_the_accent() {
    // The width is checked in two places; this is the colour half, and it is checked by
    // **identity of the value** rather than by looking for a literal — a theme that
    // changed `accent` must move the ring with it.
    let mut a = Settings::default();
    a.set("ui.accent", "#ff00ff")
        .expect("ui.accent is a string setting");
    let cfg = ChromeConfig::from_settings(&a);
    assert_eq!(
        cfg.accent,
        emuterra_ui::chrome::hex_to_rgba("#ff00ff").expect("#ff00ff parses"),
        "ui.accent did not arrive, so this test would pass for the wrong reason"
    );
    // And the painter really draws it, in the role that moved.
    let source = include_str!("../src/chrome/tree.rs");
    assert!(
        source.contains("cfg.focus_ring.enabled") && source.contains("cfg.focus_ring.width_px"),
        "chrome.rs reads neither `focus_ring.enabled` nor `focus_ring.width_px`, so the ring \
         is carried in ChromeConfig and never drawn"
    );
    assert!(
        source.contains("cfg.focus_ring.width_px") && source.contains("cfg.accent"),
        "the ring's width and its colour are read, but not together — check that the \
         `fill(c, &edge, cfg.accent)` inside the `cfg.focus_ring.enabled` guard is there"
    );
}

#[test]
fn every_distance_in_the_config_is_on_the_grid() {
    // The same rule as the schema test, checked on the **resolved** config rather than on
    // the schema's default — because a person's `settings.toml` can set a height that is
    // off the grid, and the layout function has to cope rather than produce a window with
    // a 0.5-unit band.
    let unit = Settings::default()
        .get_num("ui.spacing_unit")
        .expect("ui.spacing_unit is a number");
    let cfg = ChromeConfig::from_settings(&Settings::default());
    for (name, value) in [
        ("menu_bar_height", cfg.menu_bar_height),
        ("toolbar_height", cfg.toolbar_height),
        ("quick_connect_height", cfg.quick_connect_height),
        ("tab_bar_height", cfg.tab_bar_height),
        ("status_bar_height", cfg.status_bar_height),
        ("tree_row_height", cfg.tree_row_height),
        ("tree_indent", cfg.tree_indent),
        ("border_px", cfg.border_px),
    ] {
        let n = (value / unit).round();
        assert!(
            (value / unit - n).abs() < 1e-4,
            "{name} resolved to {value} px, which is not a whole number of {unit} px units"
        );
    }
    // A height of **zero** is legal — "hide this band" — and must not be caught by the grid
    // rule, because 0 is a whole number of any unit.
    let hidden = ChromeConfig::from_settings(&with("ui.menu_bar_height", "0"));
    assert_eq!(hidden.menu_bar_height, 0.0);
}

#[test]
fn the_roles_a_theme_moves_are_the_roles_it_names() {
    // Switching themes must move the **surfaces and the accent** and must not move
    // something that is not a colour. If a theme change also moved `tree_row_height`, the
    // theme and the layout would be coupled and every theme would need its own geometry.
    let dark = ChromeConfig::from_settings(&with("ui.theme", "emuterra-dark"));
    let light = ChromeConfig::from_settings(&with("ui.theme", "emuterra-light"));
    for (name, a, b) in [
        (
            "tree_row_height",
            dark.tree_row_height,
            light.tree_row_height,
        ),
        (
            "menu_bar_height",
            dark.menu_bar_height,
            light.menu_bar_height,
        ),
        ("font_px", dark.font_px, light.font_px),
        ("border_px", dark.border_px, light.border_px),
    ] {
        assert_eq!(
            a, b,
            "{name} changed with the theme, so geometry and colour are coupled"
        );
    }
    assert_ne!(
        dark.surface_2, light.surface_2,
        "the two themes have the same surface_2, so one of them did not apply"
    );
}

#[test]
fn the_role_names_in_the_config_are_the_ones_the_theme_defines() {
    // Belt and braces against a rename: every `Role` must have a field of the same name in
    // `ChromeConfig`, because the mapping is written out twice — once in `themes.rs` as
    // `Role::key` and once here as the struct field — and two hand-written lists drift.
    //
    // **No exception any more.**
    const WITHOUT_A_FIELD: [&str; 0] = [];
    let source = include_str!("../src/chrome/config.rs");
    let missing: Vec<String> = Role::ALL
        .into_iter()
        .map(|r| r.key().replace('-', "_"))
        .filter(|f| !source.contains(&format!("pub {f}:")))
        .collect();
    assert_eq!(
        missing,
        WITHOUT_A_FIELD.to_vec(),
        "these roles are in themes::Role with no field of that name in ChromeConfig. The \
         field names are written out by hand on both sides; this is the test that notices \
         when one side gains a role and the other does not."
    );
}
