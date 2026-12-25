//! List settings, internal flags, the small-window sidebar and the tunnel
//! row's menu.

use emuterra_session::Settings;
use emuterra_ui::chrome::{layout, ChromeConfig};

#[test]
fn a_list_setting_is_shown_and_accepted_as_comma_separated_numbers() {
    let mut s = Settings::default();
    let spec = emuterra_session::defaults::spec_for("ui.type_scale").expect("key");
    assert_eq!(
        emuterra_ui::settings_page::default_value(spec),
        "11, 13, 15"
    );
    assert_eq!(
        emuterra_ui::settings_page::current_value(&s, spec),
        "11, 13, 15"
    );
    s.set("ui.type_scale", "12, 14, 16")
        .expect("the page's spelling is accepted");
    assert_eq!(
        s.get_list("ui.type_scale"),
        Some(vec!["12".into(), "14".into(), "16".into()])
    );
    // the TOML spelling still works
    s.set("ui.type_scale", r#"["11", "13", "15"]"#)
        .expect("TOML array");
}

#[test]
fn the_internal_state_flags_are_not_rows_of_the_page() {
    for section in emuterra_session::sections::SECTIONS {
        for group in emuterra_ui::settings_page::rows_for(section, &Settings::default(), false) {
            for row in group.rows {
                assert!(
                    !emuterra_session::sections::is_internal(row.key),
                    "`{}` is drawn",
                    row.key
                );
            }
        }
    }
    // Retired internal flags no longer have a schema row.
    assert!(emuterra_session::defaults::spec_for("ui.onboarding_done").is_none());
}

#[test]
fn a_removed_onboarding_value_is_migrated_out_on_save() {
    let dir = tempfile::tempdir().expect("temporary settings directory");
    let path = dir.path().join("settings.toml");
    std::fs::write(
        &path,
        "[ui]
onboarding_done = true
",
    )
    .expect("legacy settings file");
    Settings::load(&path).expect("unknown legacy key loads and is migrated");
    Settings::update(&path, "ui.confirm_quit", "false")
        .expect("settings update succeeds after migration");
    let text = std::fs::read_to_string(path).expect("saved settings file");
    assert!(text.contains("schema = 3"), "{text}");
    assert!(text.contains("confirm_quit = false"), "{text}");
    assert!(!text.contains("onboarding_done"), "{text}");
}

#[test]
fn the_sidebar_shrinks_with_a_small_window_and_collapses_below_the_threshold() {
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let wide = layout((1600, 900), &cfg).sidebar.w;
    assert!(
        (wide - cfg.sidebar_width).abs() < 1.0,
        "a wide window keeps the width"
    );
    let small = layout((640, 480), &cfg).sidebar.w;
    assert!(small <= 640.0 * 0.4 + 1.0, "sidebar at 640 px is {small}");
    assert!(small >= 180.0, "and not below the minimum: {small}");
    assert_eq!(
        layout((420, 480), &cfg).sidebar.w,
        0.0,
        "collapsed below the threshold"
    );
}

#[test]
fn a_tunnel_row_has_its_own_menu() {
    use emuterra_ui::context_menu::{ContextAction, Rows};
    let actions: Vec<_> = Rows::Tunnel.items().iter().map(|i| i.action).collect();
    assert_eq!(
        actions,
        [
            ContextAction::TunnelStart,
            ContextAction::TunnelStop,
            ContextAction::TunnelDuplicate,
            ContextAction::TunnelEdit,
            ContextAction::TunnelDelete
        ]
    );
}

#[test]
fn the_split_menu_chooses_what_the_new_pane_of_an_ssh_pane_is() {
    use emuterra_ui::context_menu::{ContextAction, Rows};
    let actions: Vec<_> = Rows::Split.items().iter().map(|i| i.action).collect();
    assert!(actions.contains(&ContextAction::SplitUseLocal));
    assert!(actions.contains(&ContextAction::SplitUseSameHost));
}
