//! The unified design system's **contrast** and **weight** rules.
//!
//! Spec.
//!
//! ## What this file holds
//!
//! * the **four button variants** each reach the **text level** (4.5:1) on
//!   their own plate, in every shipped theme — the primary's text on the
//!   accent fill, the secondary's on its own, the ghost's on the hover plate
//!   and the danger's on the secondary's;
//! * a **field's value** and a **select's value** are drawn in the **regular**
//!   face and not in the strong one — the design system says "regular-weight
//!   text", and a bold value in a field reads as a heading.

use emuterra_session::Settings;
use emuterra_ui::chrome::{ChromeConfig, ChromeState, Hit, HitMap, Layout, ModalPanel};
use emuterra_ui::look::{button_look, danger_filled_look, FormTokens, Interaction};
use emuterra_ui::modal::{ButtonRole, ModalButton, ModalRow};

fn chrome_config() -> ChromeConfig {
    ChromeConfig::from_settings(&Settings::default())
}

fn inter() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn layout_with(cfg: &ChromeConfig, size: (u32, u32)) -> Layout {
    emuterra_ui::chrome::layout(size, cfg)
}

/// The WCAG contrast ratio between two **linear** colours.
fn contrast(a: [f32; 4], b: [f32; 4]) -> f64 {
    let luminance = |c: [f32; 4]| -> f64 {
        (0.2126 * c[0] as f64) + (0.7152 * c[1] as f64) + (0.0722 * c[2] as f64)
    };
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Every variant's text reaches the **text level** on its own plate, in every
/// shipped theme.
///
/// The four variants and the plates they are drawn on:
///
/// | variant | the plate | the text |
/// |---|---|---|
/// | `Primary` | the accent fill | the on-accent colour |
/// | `Secondary` | the secondary's own fill | the label colour |
/// | `Ghost` | the hover plate | the label colour |
/// | `Danger` | the secondary's plate | the danger colour |
#[test]
fn every_variant_reaches_the_text_level_on_its_own_plate() {
    for theme in [
        "emuterra-dark",
        "emuterra-light",
        "emuterra-classic",
        "solarized",
        "dracula",
        "one-dark",
    ] {
        let mut settings = Settings::default();
        settings
            .set("ui.theme", theme)
            .expect("the theme is one the schema accepts");
        let cfg = ChromeConfig::from_settings(&settings);
        let tokens = FormTokens::from(&cfg);

        // The **primary**: the accent fill and the on-accent text — the
        // Windows 11 dark mode's own answer (a dark text on a light accent),
        // and not a white text on a light fill.
        let primary = button_look(ButtonRole::Primary, Interaction::Rest, &tokens);
        let primary_fill = primary.fill.expect("the primary has a fill");
        let ratio = contrast(primary_fill, primary.text);
        assert!(
            ratio >= 4.5,
            "the {theme} primary draws its text at {ratio:.2}:1 on the accent fill — \
             the text level is 4.5:1"
        );

        // The **secondary**: its own plate and the label colour.
        let secondary = button_look(ButtonRole::Secondary, Interaction::Rest, &tokens);
        let secondary_fill = secondary.fill.expect("the secondary has a fill");
        let ratio = contrast(secondary_fill, secondary.text);
        assert!(
            ratio >= 4.5,
            "the {theme} secondary draws its text at {ratio:.2}:1 on its own fill"
        );

        // The **ghost**: no plate at rest and a plate under the pointer.
        let ghost = button_look(ButtonRole::Ghost, Interaction::Hover, &tokens);
        let ghost_fill = ghost.fill.expect("the ghost has a plate under the pointer");
        let ratio = contrast(ghost_fill, ghost.text);
        assert!(
            ratio >= 4.5,
            "the {theme} ghost draws its text at {ratio:.2}:1 on its hover plate"
        );

        // The **danger**: the secondary's plate and the danger colour.
        let danger = button_look(ButtonRole::Danger, Interaction::Rest, &tokens);
        let danger_fill = danger.fill.expect("the danger has a plate");
        let ratio = contrast(danger_fill, danger.text);
        assert!(
            ratio >= 4.5,
            "the {theme} danger draws its text at {ratio:.2}:1 on its plate"
        );
    }
}

/// A **filled** accent or danger button's text reaches 4.5:1 on its own fill
/// in every shipped theme, at rest, under the pointer and pressed.
#[test]
fn a_filled_accent_or_danger_button_keeps_its_text_readable() {
    for theme in [
        "emuterra-dark",
        "emuterra-light",
        "emuterra-classic",
        "solarized",
        "dracula",
        "one-dark",
    ] {
        let mut settings = Settings::default();
        settings
            .set("ui.theme", theme)
            .expect("the theme is one the schema accepts");
        let cfg = ChromeConfig::from_settings(&settings);
        let tokens = FormTokens::from(&cfg);
        for interaction in [Interaction::Rest, Interaction::Hover, Interaction::Pressed] {
            let accent = button_look(ButtonRole::Primary, interaction, &tokens);
            let fill = accent.fill.expect("the accent button has a fill");
            let ratio = contrast(fill, accent.text);
            assert!(
                ratio >= 4.5,
                "the {theme} accent button draws its text at {ratio:.2}:1 ({interaction:?})"
            );
            let danger = danger_filled_look(interaction, &tokens);
            let fill = danger.fill.expect("the danger button has a fill");
            assert_eq!(
                danger.text,
                [1.0, 1.0, 1.0, 1.0],
                "the {theme} danger button's text is white ({interaction:?})"
            );
            let ratio = contrast(fill, danger.text);
            assert!(
                ratio >= 4.5,
                "the {theme} danger button draws its text at {ratio:.2}:1 ({interaction:?})"
            );
        }
    }
}

/// A **field's value** and a **select's value** are drawn in the **regular**
/// face.
#[test]
fn a_fields_value_and_a_selects_value_are_regular_weight() {
    use emuterra_termgpu::pipeline::FaceId;

    let cfg = chrome_config();
    let l = layout_with(&cfg, (800, 600));
    let rows = vec![
        ModalRow::Input {
            key: "host".into(),
            label: "Host".into(),
            field: emuterra_ui::field::Field::with_text("192.0.2.44"),
        },
        ModalRow::Select {
            key: "auth".into(),
            label: "Auth mode".into(),
            options: vec![
                emuterra_ui::modal::SelectOption::new("always", "Always offer"),
                emuterra_ui::modal::SelectOption::new("ask", "Ask each time"),
            ],
            selected: 0,
        },
    ];
    let mut state = chrome_state(&rows);
    state.modal = Some(ModalPanel {
        help_visible: true,
        close_focused: false,
        origin: None,
        title: "Actions",
        rows: &rows,
        scroll: 0,
        icon: emuterra_ui::icons::IconId("help"),
        focus: None,
        select_popup: None,
    });
    let map = emuterra_ui::chrome::hit_map(&inter(), &l, &cfg, &state, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let chrome = emuterra_ui::chrome::paint(&inter(), &mut no_icons, &l, &cfg, &state, &map);

    let value = chrome
        .labels
        .iter()
        .find(|label| label.text == "192.0.2.44")
        .expect("the field's value is drawn");
    assert_eq!(
        value.face,
        FaceId::UI,
        "the field's value is in the strong face — the design system says regular weight"
    );
    let selected = chrome
        .labels
        .iter()
        .find(|label| label.text == "Always offer")
        .expect("the select's value is drawn");
    assert_eq!(
        selected.face,
        FaceId::UI,
        "the select's value is in the strong face — the design system says regular weight"
    );
}

/// The window's empty state, so the painter has a panel to draw.
fn chrome_state(_rows: &[ModalRow]) -> ChromeState<'static> {
    ChromeState {
        // The **Hosts page** and the **Keybindings page**: no page is
        // showing in a state that is built by hand.
        hosts_page: None,
        keybindings_page: None,
        menu: &[],
        toolbar: &[],
        tabs: &[],
        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree: &[],
        uncollapsed: &[],
        sessions_empty: None,
        selected_row: None,
        sidebar_search: None,
        side_tab: emuterra_ui::chrome::SideTab::Sessions,
        overlay: &[],
        context: None,
        hovered: None,
        pressed: None,
        scrollbar: emuterra_ui::chrome::Scrollbar::default(),
        home: None,
        search: None,
        modal: None,
        tab_scroll: 0,
        tiles: None,
        sidebar_filter: None,
        transfer_line: None,
        files_page: None,
        settings_page: None,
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
        menu_bar: None,
        tooltip: None,
        status: emuterra_ui::chrome::StatusStrip::default(),
    }
}

/// The **foot's** buttons are the four variants, and the danger one is the
/// destructive primary — the case the filled danger belongs to.
#[test]
fn the_four_variants_are_the_ones_the_design_system_names() {
    let buttons = [
        ModalButton::new("ok", "OK").primary(),
        ModalButton::new("cancel", "Cancel"),
        ModalButton::new("browse", "Browse…"),
        ModalButton::new("delete", "Delete").destructive_primary(),
    ];
    let roles: Vec<ButtonRole> = buttons.iter().map(|b| b.role).collect();
    assert_eq!(
        roles,
        vec![
            ButtonRole::Primary,
            ButtonRole::Secondary,
            ButtonRole::Secondary,
            ButtonRole::Danger
        ]
    );
    assert!(buttons[3].destructive_primary);
    assert!(!buttons[0].destructive_primary);
}

/// The foot's **whole-window commands** stand at the **left** and the panel's
/// own answers at the **right**.
#[test]
fn the_foots_whole_window_commands_stand_at_the_left() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, (800, 600));
    let rows = vec![ModalRow::Buttons {
        buttons: vec![
            ModalButton::new("import", "Import…").in_foot_left(),
            ModalButton::new("details", "Details…").in_foot_left(),
            ModalButton::new("close", "Close"),
            ModalButton::new("new", "New…").primary(),
        ],
        selected: 2,
    }];
    let mut state = chrome_state(&rows);
    state.modal = Some(ModalPanel {
        help_visible: true,
        close_focused: false,
        origin: None,
        title: "Hosts",
        rows: &rows,
        scroll: 0,
        icon: emuterra_ui::icons::IconId("help"),
        focus: None,
        select_popup: None,
    });
    let map: HitMap = emuterra_ui::chrome::hit_map(&inter(), &l, &cfg, &state, 0.0);
    let band_of = |key: &str| {
        map.modal_buttons
            .iter()
            .find(|target| match target.hit {
                // The panel has **one** row of buttons, so the hit map's
                // ordinal is the button's own index in it.
                Hit::ModalButton(ordinal) => match &rows[0] {
                    ModalRow::Buttons { buttons, .. } => {
                        buttons.get(ordinal).map(|b| b.key == key).unwrap_or(false)
                    }
                    _ => false,
                },
                _ => false,
            })
            .map(|target| target.band)
    };
    let import = band_of("import").expect("the import button is a target");
    let details = band_of("details").expect("the details button is a target");
    let new = band_of("new").expect("the new button is a target");
    let close = band_of("close").expect("the close button is a target");

    assert!(
        import.x < details.x,
        "the left group is not in the caller's order: {import:?} {details:?}"
    );
    // The two groups share a line when they fit on it together, and the right
    // group stands on the line below when the panel is too narrow for both
    // (96 px buttons at 800 x 600): they never overlap.
    assert!(
        details.x + details.w <= new.x + 0.01 || details.y + details.h <= new.y + 0.01,
        "the left group runs into the right one: {details:?} {new:?}"
    );
    assert!(
        new.x < close.x,
        "the primary is not the first of the right group: {new:?} {close:?}"
    );
    // And the right group stands at the row's **right** edge.
    let right_edge = map
        .modal_buttons
        .iter()
        .map(|target| target.band.x + target.band.w)
        .fold(0.0f32, f32::max);
    assert!(
        (close.x + close.w - right_edge).abs() < 1.0,
        "the right group does not stand on the row's right edge: {close:?} at {right_edge}"
    );
}

/// The hit map's own answer for the modal's buttons — the geometry the painter
/// draws with.
#[test]
fn the_modal_buttons_are_targets() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, (800, 600));
    let rows = vec![ModalRow::Buttons {
        buttons: vec![ModalButton::new("ok", "OK").primary()],
        selected: 0,
    }];
    let mut state = chrome_state(&rows);
    state.modal = Some(ModalPanel {
        help_visible: true,
        close_focused: false,
        origin: None,
        title: "Actions",
        rows: &rows,
        scroll: 0,
        icon: emuterra_ui::icons::IconId("help"),
        focus: None,
        select_popup: None,
    });
    let map: HitMap = emuterra_ui::chrome::hit_map(&inter(), &l, &cfg, &state, 0.0);
    assert!(map
        .modal_buttons
        .iter()
        .any(|target| target.hit == Hit::ModalButton(0)));
}
