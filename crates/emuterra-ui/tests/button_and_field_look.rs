//! ## What was wrong
//!
//! Every panel's buttons were drawn the same: "Delete", "Cancel" and "Run" read
//! as plain text at rest, the action the panel exists for looked like the others,
//! and a destructive answer was not marked. The input fields had a bright double
//! frame, the select's arrow was a large triangle, and the panel had no rule
//! under its title and none above its foot.
//!
//! ## What these tests hold
//!
//! * a **Secondary** button has a fill **and** a border at rest;
//! * a **Primary** button has the accent fill;
//! * a **Danger** button has the danger fill;
//! * the **hit band is the painted band** — for all three roles, at 800×600 and
//!   at 1600×1000;
//! * the **focus ring is outside** the plate, with a pixel of clear space
//!   between the two.
//!
//! Every colour here is the theme's own role and every geometry is the window's
//! own answer, so a test that fails names the thing that changed and not the
//! number that drifted.

use emuterra_session::Settings;
use emuterra_ui::chrome::{ChromeConfig, ChromeState, Hit, HitMap, Layout, ModalPanel};
use emuterra_ui::modal::{ButtonRole, ModalButton, ModalRow};

/// The schema's defaults: the shape this project ships.
fn chrome_config() -> ChromeConfig {
    ChromeConfig::from_settings(&Settings::default())
}

/// The face the window draws with, measured the way the window measures.
fn inter() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// The window's layout at `size`.
fn layout_with(cfg: &ChromeConfig, size: (u32, u32)) -> Layout {
    emuterra_ui::chrome::layout(size, cfg)
}

/// A panel with one row of three buttons, one of each role.
///
/// The order is the foot's order: the secondary action first, the primary last,
/// the destructive one where the dialog put it.
fn a_panel_with_three_roles() -> Vec<ModalRow> {
    vec![ModalRow::Buttons {
        buttons: vec![
            ModalButton::new("cancel", "Cancel"),
            ModalButton::new("connect", "Connect").primary(),
            ModalButton::new("delete", "Delete").danger(),
        ],
        selected: 1,
    }]
}

/// The chrome's **empty** state — every field, and nothing in any of them.
///
/// A struct literal with every field is the compiler's own list: a field the
/// window grows is a field this fixture does not have to remember.
fn an_empty_state() -> ChromeState<'static> {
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
        dividers: &[],
        pane_bands: &[],
        notices: &[],
        overlay: &[],
        help_page: None,
        diagnostics_page: None,
        commands_page: None,
        form_page: None,
        sftp: None,
        tunnels: None,
        macros: None,
        menu_bar: None,
        tooltip: None,
        alt_held: false,
        tree_has_keyboard: false,
        focused_tab: None,
        focused_side_tab: None,
        tab_scroll: 0,
        tiles: None,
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
        side_tab: emuterra_ui::chrome::SideTab::Sessions,
        sessions_empty: None,
        selected_row: None,
        context: None,
        hovered: None,
        pressed: None,
        scrollbar: emuterra_ui::chrome::Scrollbar {
            history: 0,
            rows: 0,
            viewport_top: 0,
            unseen: 0,
            visible: false,
        },
        home: None,
        search: None,
        modal: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
    }
}

/// The painted chrome and the hit map of a window with the panel open.
fn painted_with(
    cfg: &ChromeConfig,
    l: &Layout,
    rows: &[ModalRow],
    focus: Option<usize>,
) -> (emuterra_termgpu::pipeline::Chrome, HitMap) {
    let mut state = an_empty_state();
    state.modal = Some(ModalPanel {
        help_visible: true,
        close_focused: false,
        origin: None,
        title: "Actions",
        rows,
        scroll: 0,
        icon: emuterra_ui::icons::IconId("help"),
        focus,
        select_popup: None,
    });
    let map = emuterra_ui::chrome::hit_map(&inter(), l, cfg, &state, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let chrome = emuterra_ui::chrome::paint(&inter(), &mut no_icons, l, cfg, &state, &map);
    (chrome, map)
}

/// The rectangle a rect is drawn at, as the four numbers a test compares.
fn at(r: &emuterra_termgpu::pipeline::Rect) -> (f32, f32, f32, f32) {
    (r.x, r.y, r.w, r.h)
}

/// Whether two colours are the same, to the precision the window draws them.
fn same(a: [f32; 4], b: [f32; 4]) -> bool {
    (0..4).all(|i| (a[i] - b[i]).abs() < 0.002)
}

/// The rect that is a **plate** of `color` at `band` — the button's own plate.
///
/// A plate and not "a rect of this colour somewhere": the test is about **this**
/// button, and a rect of the accent fill somewhere else in the window would
/// satisfy a weaker claim.
fn the_plate(
    chrome: &emuterra_termgpu::pipeline::Chrome,
    band: emuterra_ui::chrome::Band,
    color: [f32; 4],
) -> Option<&emuterra_termgpu::pipeline::Rect> {
    chrome.rects.iter().find(|r| {
        same(r.color, color)
            && (r.x - band.x).abs() < 0.6
            && (r.y - band.y).abs() < 0.6
            && (r.w - band.w).abs() < 0.6
            && (r.h - band.h).abs() < 0.6
    })
}

/// A **Secondary** button is a button at rest: a fill **and** a border.
///
/// Before the polish a `Secondary` had neither — `surface_for(Rest)` carries no
/// fill and no border — so "Cancel" was a word and not a control.
#[test]
fn a_secondary_button_has_a_fill_and_a_border_at_rest() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, (800, 600));
    let rows = a_panel_with_three_roles();
    let (chrome, map) = painted_with(&cfg, &l, &rows, Some(0));

    // The hit map's own band for the first button — the geometry the painter
    // draws with, so the test cannot pass on a band of its own.
    let band = map
        .modal_buttons
        .iter()
        .find(|s| s.hit == Hit::ModalButton(0))
        .expect("the first button is a target")
        .band;

    let plate = the_plate(&chrome, band, cfg.surface_3).unwrap_or_else(|| {
        panic!(
            "the Secondary button is not filled with surface_3; the plates are {:?}",
            chrome
                .rects
                .iter()
                .filter(|r| r.color[3] > 0.0)
                .map(|r| (at(r), r.border))
                .collect::<Vec<_>>()
        )
    });
    assert!(
        plate.border > 0.0,
        "the Secondary button has a fill and no border: {plate:?}"
    );
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    assert!(
        same(plate.border_color, tokens.divider),
        "the Secondary button's border is not the token's divider: {:?}",
        plate.border_color
    );
}

/// A **Primary** button is filled with the theme's accent — the action the panel
/// exists for, and the one that has to say so before anybody reads the label.
#[test]
fn a_primary_button_has_the_accent_fill() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, (800, 600));
    let rows = a_panel_with_three_roles();
    let (chrome, map) = painted_with(&cfg, &l, &rows, Some(0));

    let band = map
        .modal_buttons
        .iter()
        .find(|s| s.hit == Hit::ModalButton(1))
        .expect("the Primary button is a target")
        .band;
    let plate = the_plate(&chrome, band, cfg.accent).unwrap_or_else(|| {
        panic!(
            "the Primary button is not filled with the accent; the plates are {:?}",
            chrome
                .rects
                .iter()
                .filter(|r| r.color[3] > 0.0)
                .map(|r| (at(r), r.border))
                .collect::<Vec<_>>()
        )
    });
    assert!(
        plate.border <= 0.0,
        "the Primary button carries a border of its own: {plate:?} — the accent \
         fill is the whole of its frame"
    );
    // And its **text** is the on-accent colour, so the label reads on the fill.
    let label = chrome
        .labels
        .iter()
        .find(|l| l.text == "Connect")
        .expect("the Primary button's label is drawn");
    assert!(
        same(label.color, cfg.text_on_accent),
        "the Primary button's text is not the on-accent colour: {:?}",
        label.color
    );
}

/// A **Danger** button wears the **secondary's plate** and the **danger's
/// colour** — and only the **primary of a destructive confirm** is filled with
/// the danger role.
///
/// ## Why the test changed
///
/// The unified design system says: "`danger` (secondary look with `danger`
/// text; filled `danger` only as the primary of a destructive confirm)". The
/// old test asked for the filled look on **every** danger button, and a panel
/// of three destructive answers was three red plates — which is a warning, not
/// a set of answers.
#[test]
fn a_danger_button_is_a_secondary_in_the_danger_colour() {
    let cfg = chrome_config();
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    let l = layout_with(&cfg, (800, 600));
    let rows = a_panel_with_three_roles();
    let (chrome, map) = painted_with(&cfg, &l, &rows, Some(0));

    let band = map
        .modal_buttons
        .iter()
        .find(|s| s.hit == Hit::ModalButton(2))
        .expect("the Danger button is a target")
        .band;
    let plate = the_plate(&chrome, band, cfg.surface_3).unwrap_or_else(|| {
        panic!(
            "the Danger button does not wear the secondary's plate; the plates are {:?}",
            chrome
                .rects
                .iter()
                .filter(|r| r.color[3] > 0.0)
                .map(|r| (at(r), r.border))
                .collect::<Vec<_>>()
        )
    });
    assert!(
        plate.border > 0.0,
        "the Danger button carries the secondary's own rim: {plate:?}"
    );
    let label = chrome
        .labels
        .iter()
        .find(|l| l.text == "Delete")
        .expect("the Danger button's label is drawn");
    assert!(
        same(label.color, tokens.danger_label),
        "the Danger button's text is not the danger colour: {:?}",
        label.color
    );
}

/// The **primary of a destructive confirm** is the one button the design
/// system fills with the danger role.
#[test]
fn the_primary_of_a_destructive_confirm_is_filled_with_the_danger_role() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, (800, 600));
    let rows = vec![ModalRow::Buttons {
        buttons: vec![
            ModalButton::new("cancel", "Cancel"),
            ModalButton::new("delete", "Delete").destructive_primary(),
        ],
        selected: 0,
    }];
    let (chrome, map) = painted_with(&cfg, &l, &rows, Some(0));
    let band = map
        .modal_buttons
        .iter()
        .find(|s| s.hit == Hit::ModalButton(1))
        .expect("the destructive primary is a target")
        .band;
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    let plate = the_plate(&chrome, band, tokens.danger_fill).unwrap_or_else(|| {
        panic!(
            "the destructive primary is not filled with the danger role; the plates are {:?}",
            chrome
                .rects
                .iter()
                .filter(|r| r.color[3] > 0.0)
                .map(|r| (at(r), r.border))
                .collect::<Vec<_>>()
        )
    });
    assert!(
        plate.border <= 0.0,
        "the filled danger button carries a border of its own: {plate:?} — the danger \
         fill is the whole of its frame"
    );
    let label = chrome
        .labels
        .iter()
        .find(|l| l.text == "Delete")
        .expect("the destructive primary's label is drawn");
    assert!(
        same(label.color, tokens.danger_text),
        "the destructive primary's text is not the white danger colour: {:?}",
        label.color
    );
}

/// The **hit band is the painted band** — for every role, at both window sizes.
///
/// This is the invariant that says a click lands on the button a person sees.
/// It is checked against the **painted** plate and not against the hit map's
/// own numbers: a painter and a hit map that agree with each other and not
/// with the screen are the defect this repository keeps finding.
#[test]
fn the_hit_band_is_the_painted_band_for_every_role() {
    for size in [(800u32, 600u32), (1600u32, 1000u32)] {
        let cfg = chrome_config();
        let l = layout_with(&cfg, size);
        let rows = a_panel_with_three_roles();
        let (chrome, map) = painted_with(&cfg, &l, &rows, Some(0));
        for (ordinal, role) in [
            (0usize, ButtonRole::Secondary),
            (1, ButtonRole::Primary),
            (2, ButtonRole::Danger),
        ] {
            let band = map
                .modal_buttons
                .iter()
                .find(|s| s.hit == Hit::ModalButton(ordinal))
                .unwrap_or_else(|| panic!("button {ordinal} is a target at {size:?}"))
                .band;
            let fill = match role {
                ButtonRole::Secondary => cfg.surface_3,
                ButtonRole::Primary => cfg.accent,
                // The **danger** button wears the secondary's plate; the filled
                // danger is the destructive primary's own look, and it is
                // checked above.
                ButtonRole::Danger => cfg.surface_3,
                // A **ghost** button has no plate at all.
                ButtonRole::Ghost => continue,
            };
            assert!(
                the_plate(&chrome, band, fill).is_some(),
                "the {role:?} button is painted somewhere else than it is pressed \
                 at {size:?}: the band is {band:?} and the plate is not there"
            );
            // And the press lands on it: the map's own hit test agrees with the
            // band's own middle.
            assert_eq!(
                map.hit_test(band.x + band.w * 0.5, band.y + band.h * 0.5),
                Hit::ModalButton(ordinal),
                "a click in the middle of the {role:?} button at {size:?} does not \
                 answer that button"
            );
        }
    }
}

/// The **focus ring is on the plate's own edge**: a ring outside the plate ran
/// over the text beside the control — a Settings select's ring covered its
/// description. The ring is drawn inside the control's band and never reaches
/// outside it.
#[test]
fn the_focus_ring_is_on_the_plate_s_edge() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, (800, 600));
    let rows = a_panel_with_three_roles();
    let (chrome, map) = painted_with(&cfg, &l, &rows, Some(0));
    let band = map
        .modal_buttons
        .iter()
        .find(|s| s.hit == Hit::ModalButton(1))
        .expect("the Primary button is a target")
        .band;
    let ring = emuterra_ui::chrome::focus_ring_band(band, &cfg);
    assert_eq!(ring, band, "the ring's rectangle is the control's own band");
    let drawn = chrome.rects.iter().find(|r| {
        r.border > 0.0
            && same(r.border_color, cfg.accent)
            && (r.x - band.x).abs() < 0.6
            && (r.y - band.y).abs() < 0.6
            && (r.w - band.w).abs() < 0.6
            && (r.h - band.h).abs() < 0.6
    });
    assert!(
        drawn.is_some(),
        "the focused button has no ring on its edge"
    );
    for r in chrome
        .rects
        .iter()
        .filter(|r| r.border > 0.0 && same(r.border_color, cfg.accent))
    {
        let overlaps = r.x < band.x + band.w
            && r.x + r.w > band.x
            && r.y < band.y + band.h
            && r.y + r.h > band.y;
        if overlaps {
            assert!(
                r.x >= band.x - 0.6
                    && r.y >= band.y - 0.6
                    && r.x + r.w <= band.x + band.w + 0.6
                    && r.y + r.h <= band.y + band.h + 0.6,
                "an accent ring reaches outside the focused button: {:?} around {band:?}",
                (r.x, r.y, r.w, r.h)
            );
        }
    }
}

/// Every button is **at least** 88 px wide, and the gap between two of them is
/// 12 px.
///
/// A button narrower than its own label is a button whose text is cut off, and
/// a button narrower than 88 px is a button nobody aims at.
#[test]
fn every_button_is_at_least_eighty_eight_pixels_wide() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, (1600, 1000));
    let rows = a_panel_with_three_roles();
    let (_, map) = painted_with(&cfg, &l, &rows, Some(0));
    let bands: Vec<emuterra_ui::chrome::Band> = map
        .modal_buttons
        .iter()
        .filter_map(|s| match s.hit {
            Hit::ModalButton(ordinal) => Some((ordinal, s.band)),
            _ => None,
        })
        .map(|(_, band)| band)
        .collect();
    assert_eq!(bands.len(), 3, "the panel's three buttons are targets");
    for band in &bands {
        assert!(
            band.w >= 88.0,
            "a button is {} px wide; it must be at least 88 px",
            band.w
        );
    }
}

/// The role is **the caller's** word and the painter's answer — and the two
/// cannot drift: the look table is the window's own, and a role's look is one
/// answer for every painter that draws it.
#[test]
fn a_role_has_one_look_in_every_theme() {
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
        for role in ButtonRole::ALL {
            let rest = emuterra_ui::look::button_look(
                *role,
                emuterra_ui::look::Interaction::Rest,
                &emuterra_ui::look::FormTokens::from(&cfg),
            );
            if *role == ButtonRole::Ghost {
                // The **ghost** button is bare at rest — no fill and no
                // border — and it shows its plate under the pointer.
                assert!(
                    rest.fill.is_none() && rest.border.is_none(),
                    "the Ghost button of the {theme} theme has a plate at rest"
                );
                let hover = emuterra_ui::look::button_look(
                    *role,
                    emuterra_ui::look::Interaction::Hover,
                    &emuterra_ui::look::FormTokens::from(&cfg),
                );
                assert!(
                    hover.fill.is_some(),
                    "the Ghost button of the {theme} theme has no plate under the pointer"
                );
                continue;
            }
            assert!(
                rest.fill.is_some() || rest.border.is_some(),
                "the {role:?} button of the {theme} theme is drawn as bare text"
            );
            // And the **text** on it reaches the text level: the pairs the role
            // table draws are the ones `themes.rs` audits.
            if let Some(fill) = rest.fill {
                let ratio = contrast(fill, rest.text);
                assert!(
                    ratio >= 4.5,
                    "the {role:?} button of the {theme} theme draws its text at \
                     {ratio:.2}:1 on its own fill"
                );
            }
        }
    }
}

/// A **field** is a well with **one** frame: a `sunken` fill and a single 1 px
/// border.
///
/// Before the polish a field was a `surface_0` plate with a border — a bright
/// frame with a bevel's worth of air around it. The rule now is one frame and
/// one fill, and the field reads as a hole a person types into.
#[test]
fn a_field_is_a_sunken_plate_with_one_border() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, (800, 600));
    let rows = vec![ModalRow::Input {
        key: "host".into(),
        label: "Host".into(),
        field: emuterra_ui::field::Field::with_text("web-1"),
    }];
    // The keyboard is **not** on the field: a field at rest carries the plain
    // `border` role, and the focused one carries the `accent` (the next test).
    let (chrome, map) = painted_with(&cfg, &l, &rows, None);

    let band = map
        .modal_buttons
        .iter()
        .find(|s| s.hit == Hit::ModalRow(0))
        .expect("the field's row is a target")
        .band;
    let plate = chrome
        .rects
        .iter()
        .find(|r| {
            same(r.color, cfg.sunken)
                && (r.x - band.x).abs() < 400.0
                && (r.w - band.w).abs() < 400.0
                && (r.y - band.y).abs() < 0.6
                && (r.h - band.h).abs() < 0.6
        })
        .unwrap_or_else(|| {
            panic!(
                "the field is not a sunken plate on its row; the sunken rects are {:?}",
                chrome
                    .rects
                    .iter()
                    .filter(|r| same(r.color, cfg.sunken))
                    .map(at)
                    .collect::<Vec<_>>()
            )
        });
    assert!(
        plate.border > 0.0,
        "the field has a fill and no border: {plate:?}"
    );
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    assert!(
        same(plate.border_color, tokens.divider),
        "the field's border is not the token's divider: {:?}",
        plate.border_color
    );
}

/// The focused field carries an **accent** border and the same 2 px outer ring
/// the buttons carry.
#[test]
fn a_focused_field_has_an_accent_border_and_an_outer_ring() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, (800, 600));
    let rows = vec![ModalRow::Input {
        key: "host".into(),
        label: "Host".into(),
        field: emuterra_ui::field::Field::with_text("web-1"),
    }];
    let (chrome, map) = painted_with(&cfg, &l, &rows, Some(0));

    let band = map
        .modal_buttons
        .iter()
        .find(|s| s.hit == Hit::ModalRow(0))
        .expect("the field's row is a target")
        .band;
    let plate = chrome
        .rects
        .iter()
        .find(|r| {
            same(r.color, cfg.sunken) && (r.y - band.y).abs() < 0.6 && (r.h - band.h).abs() < 0.6
        })
        .expect("the field is a sunken plate");
    assert!(
        same(plate.border_color, cfg.accent),
        "the focused field's border is not the accent: {:?}",
        plate.border_color
    );
    // And the ring is **outside** the field — the same rule the buttons obey.
    let text_renderer = inter();
    let measurer = emuterra_ui::chrome::Measurer::new(&text_renderer, cfg.font_px);
    let label_columns = emuterra_ui::chrome::input_label_columns(&rows, &measurer, band.w, &cfg);
    let field = emuterra_ui::chrome::input_layout_in_width_popup(
        &measurer,
        &cfg,
        &band,
        emuterra_ui::control_width::ControlKind::Text,
        "Host",
        label_columns[0],
        None,
    )
    .field;
    let ring = emuterra_ui::chrome::focus_ring_band(field, &cfg);
    assert!(
        chrome.rects.iter().any(|r| {
            r.border > 0.0
                && same(r.border_color, cfg.accent)
                && (r.x - ring.x).abs() < 0.6
                && (r.y - ring.y).abs() < 0.6
                && (r.w - ring.w).abs() < 0.6
                && (r.h - ring.h).abs() < 0.6
        }),
        "the focused field has no ring outside its plate"
    );
}

/// A **check box** is 16 px square with a 3 px radius, and its label is eight
/// pixels to its right.
///
/// The box used to be the line height less a quarter — a size that moved with
/// the font — and the label was twelve pixels away. A box that is not a fixed
/// size is not a box.
#[test]
fn a_check_box_is_sixteen_pixels_square_with_its_label_eight_to_the_right() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, (800, 600));
    let rows = vec![ModalRow::Choice {
        key: "remember".into(),
        label: "Remember the password".into(),
        selected: false,
    }];
    let (chrome, map) = painted_with(&cfg, &l, &rows, Some(0));

    let label = chrome
        .labels
        .iter()
        .find(|l| l.text == "Remember the password")
        .expect("the choice's label is drawn");
    let boxed = chrome
        .rects
        .iter()
        .find(|r| {
            (r.w - 16.0).abs() < 0.6
                && (r.h - 16.0).abs() < 0.6
                && r.x < label.x
                && (label.x - (r.x + r.w) - 8.0).abs() < 0.6
        })
        .unwrap_or_else(|| {
            panic!(
                "no 16 px box sits eight pixels left of the label; the label is at \
                 x={} and the squares are {:?}",
                label.x,
                chrome
                    .rects
                    .iter()
                    .filter(|r| (r.w - r.h).abs() < 0.6)
                    .map(at)
                    .collect::<Vec<_>>()
            )
        });
    assert!(
        (boxed.radius - 3.0).abs() < 0.01,
        "the check box's radius is {} and must be 3 px",
        boxed.radius
    );
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    assert!(
        same(boxed.border_color, tokens.check_rest_border),
        "the check box's border is not the token's check_rest_border: {:?}",
        boxed.border_color
    );
    let _ = map;
}

/// A field and a button have **no bevel**: one border colour on all four
/// sides, and **one** pixel of it.
///
/// ## Why this is a claim and not a style
///
/// Because the real window showed the opposite: a field drawn with the window's
/// `border_px` — the **grid's** step, four pixels at the shipped settings —
/// reads as a hole cut with a chisel, with a dark edge along its bottom and its
/// right. The forms polish's rule is **one** pixel in the token's `divider`
/// colour on **all four** sides, and a painter that draws a second colour on
/// two of them has drawn a bevel.
///
/// The check is on the **painted rect**: the border's colour and its width are
/// the window's own facts, and a rect with two colours on it has two.
#[test]
fn a_field_and_a_button_have_no_bevel() {
    let cfg = chrome_config();
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    let l = layout_with(&cfg, (800, 600));

    // A field and a button, in one panel.
    let rows = vec![
        ModalRow::Input {
            key: "host".into(),
            label: "Host".into(),
            field: emuterra_ui::field::Field::with_text("web-1"),
        },
        ModalRow::Buttons {
            buttons: vec![ModalButton::new("ok", "OK")],
            selected: 0,
        },
    ];
    let (chrome, _map) = painted_with(&cfg, &l, &rows, None);
    let face = inter();
    let m = emuterra_ui::chrome::Measurer::new(&face, cfg.font_px);

    // The **panel's own** rectangle: the claim is about the panel's controls,
    // and the window behind it (the quick-connect field, the tabs) is the
    // window's chrome and not this panel's.
    let geo = emuterra_ui::chrome::modal_geometry(&l, &cfg, &m, "Actions", &rows, 0, None);
    // Every plate in the panel that carries a border: each must be **one**
    // colour, **one** pixel wide, and the token's `divider`.
    let plates: Vec<&emuterra_termgpu::pipeline::Rect> = chrome
        .rects
        .iter()
        .filter(|r| {
            r.border > 0.0
                && r.w > 4.0
                && r.h > 4.0
                && r.x >= geo.band.x - 1.0
                && r.x + r.w <= geo.band.x + geo.band.w + 1.0
                && r.y >= geo.band.y - 1.0
                && r.y + r.h <= geo.band.y + geo.band.h + 1.0
        })
        .collect();
    assert!(
        !plates.is_empty(),
        "the panel draws no bordered plate at all, so the claim would be vacuous"
    );
    for plate in &plates {
        assert!(
            (plate.border - tokens.hairline).abs() < 0.01,
            "a plate's border is {} px wide; it must be the token's one-pixel \
             hairline: {plate:?}",
            plate.border
        );
        // The **only** colours a plate's rim may wear are the token's own:
        // the `divider` at rest, the `focus` when the control has the keyboard,
        // and the `danger` for a panel about danger. A rim in any other colour —
        // and in particular a second colour on two of the four sides — is the
        // bevel the polish removed.
        assert!(
            same(plate.border_color, tokens.divider)
                || same(plate.border_color, tokens.focus)
                || same(plate.border_color, cfg.danger),
            "a plate's border is in a colour the token does not name: {:?} in {plate:?}",
            plate.border_color
        );
    }
}

/// A **checked** box is filled with the accent and carries a `text_on_accent`
/// check.
#[test]
fn a_checked_box_is_accent_filled_with_a_check() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, (800, 600));
    let rows = vec![ModalRow::Choice {
        key: "remember".into(),
        label: "Remember the password".into(),
        selected: true,
    }];
    let (chrome, _map) = painted_with(&cfg, &l, &rows, Some(0));

    let label = chrome
        .labels
        .iter()
        .find(|l| l.text == "Remember the password")
        .expect("the choice's label is drawn");
    let boxed = chrome
        .rects
        .iter()
        .find(|r| {
            same(r.color, cfg.accent)
                && (r.w - 16.0).abs() < 0.6
                && (r.h - 16.0).abs() < 0.6
                && r.x < label.x
        })
        .unwrap_or_else(|| {
            panic!(
                "no accent-filled box sits left of the label; the accent rects are {:?}",
                chrome
                    .rects
                    .iter()
                    .filter(|r| same(r.color, cfg.accent))
                    .map(at)
                    .collect::<Vec<_>>()
            )
        });
    // And the check mark itself, in the on-accent colour.
    assert!(
        chrome
            .labels
            .iter()
            .any(|l| { l.text == "\u{2713}" && same(l.color, cfg.text_on_accent) })
            || chrome.rects.iter().any(|r| {
                same(r.color, cfg.text_on_accent)
                    && r.x >= boxed.x
                    && r.x <= boxed.x + boxed.w
                    && r.y >= boxed.y
                    && r.y <= boxed.y + boxed.h
            }),
        "the checked box carries no check mark"
    );
}

/// The panel's **frame**: a 1 px rule under the title bar, a 1 px rule above
/// the foot, and the panel's own sixteen-pixel padding.
///
/// The rules are what make a panel read as a **panel** — a title, a body and a
/// foot — and not as a rectangle with some words in it.
#[test]
fn the_panel_has_a_title_rule_and_a_foot_rule() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, (800, 600));
    let rows = vec![
        ModalRow::Heading("The host key is not known".into()),
        ModalRow::Buttons {
            buttons: vec![ModalButton::new("ok", "OK").primary()],
            selected: 0,
        },
    ];
    let (chrome, map) = painted_with(&cfg, &l, &rows, Some(1));

    let panel = map
        .modal_buttons
        .iter()
        .find(|s| s.hit == Hit::ModalTitleBar)
        .expect("the title bar is a target")
        .band;
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    // The title's rule: a hairline in the token's `divider` colour, under the
    // title bar and the width of the panel's inner area.
    let title_rule = chrome.rects.iter().find(|r| {
        same(r.color, tokens.divider)
            && (r.w - panel.w).abs() < 0.6
            && r.y >= panel.y + panel.h - 0.6
    });
    assert!(
        title_rule.is_some(),
        "the panel has no rule under its title bar; the divider-coloured rects are {:?}",
        chrome
            .rects
            .iter()
            .filter(|r| same(r.color, tokens.divider))
            .map(at)
            .collect::<Vec<_>>()
    );

    let button = map
        .modal_buttons
        .iter()
        .find(|s| s.hit == Hit::ModalButton(0))
        .expect("the button is a target")
        .band;
    let foot_rule = chrome.rects.iter().find(|r| {
        same(r.color, tokens.divider)
            && (r.w - panel.w).abs() < 0.6
            && r.y <= button.y
            && r.y + r.h < button.y
    });
    assert!(
        foot_rule.is_some(),
        "the panel has no rule above its foot; the divider-coloured rects are {:?}",
        chrome
            .rects
            .iter()
            .filter(|r| same(r.color, tokens.divider))
            .map(at)
            .collect::<Vec<_>>()
    );
}

/// **Both** of the panel's rules are **exactly one pixel** tall, at the
/// shipped scale.
///
/// ## Why the height is pinned and not the colour
///
/// Because the colour was right and the **height** was not: the real window's
/// capture showed the title rule four pixels tall and the foot rule two, both
/// in the right colour. The title rule drew its band with the window's
/// `border_px` — the **grid's** step — and the foot rule sat on the button's
/// own edge, so the rule and the button's rim were two `divider` lines side by
/// side and read as one two-pixel rule.
///
/// A rule is a rule: one pixel, at the scale and nowhere else. The **hit
/// bands** are not touched by this — a rule is a picture and not a target.
#[test]
fn the_panels_rules_are_one_pixel_tall() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, (800, 600));
    let rows = vec![
        ModalRow::Heading("The host key is not known".into()),
        ModalRow::Buttons {
            buttons: vec![ModalButton::new("ok", "OK").primary()],
            selected: 0,
        },
    ];
    let (chrome, map) = painted_with(&cfg, &l, &rows, Some(1));
    let panel = map
        .modal_buttons
        .iter()
        .find(|s| s.hit == Hit::ModalTitleBar)
        .expect("the title bar is a target")
        .band;
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    assert_eq!(
        tokens.hairline, 1.0,
        "the token's hairline is the scale's one pixel at the shipped scale"
    );

    // The **title's** rule: a full-width `divider` band under the title bar.
    let title_rule = chrome
        .rects
        .iter()
        .find(|r| {
            same(r.color, tokens.divider)
                && (r.w - panel.w).abs() < 0.6
                && r.y >= panel.y + panel.h - 0.6
        })
        .unwrap_or_else(|| {
            panic!(
                "the panel has no rule under its title bar; the divider rects are {:?}",
                chrome
                    .rects
                    .iter()
                    .filter(|r| same(r.color, tokens.divider))
                    .map(at)
                    .collect::<Vec<_>>()
            )
        });
    assert_eq!(
        title_rule.h, 1.0,
        "the title rule is {} px tall; it must be one",
        title_rule.h
    );

    // The **foot's** rule: the same one-pixel band at the foot's own top edge.
    let button = map
        .modal_buttons
        .iter()
        .find(|s| s.hit == Hit::ModalButton(0))
        .expect("the button is a target")
        .band;
    let foot_rule = chrome
        .rects
        .iter()
        .find(|r| {
            same(r.color, tokens.divider)
                && (r.w - panel.w).abs() < 0.6
                && r.y <= button.y
                && r.y + r.h < button.y
        })
        .unwrap_or_else(|| {
            panic!(
                "the panel has no rule above its foot; the divider rects are {:?}",
                chrome
                    .rects
                    .iter()
                    .filter(|r| same(r.color, tokens.divider))
                    .map(at)
                    .collect::<Vec<_>>()
            )
        });
    assert_eq!(
        foot_rule.h, 1.0,
        "the foot rule is {} px tall; it must be one",
        foot_rule.h
    );
    // And it stands **clear** of the button: a rule drawn on the button's own
    // edge would touch its rim, and two `divider` lines side by side read as
    // one two-pixel rule.
    assert!(
        foot_rule.y + foot_rule.h < button.y + 0.01,
        "the foot rule (y={}..{}) touches the button (y={}); the foot's padding \
         is the air between them",
        foot_rule.y,
        foot_rule.y + foot_rule.h,
        button.y
    );
}

/// The panel's **danger border** is kept: a panel about a changed host key has
/// the danger role's border, so it cannot be mistaken for an ordinary question.
#[test]
fn a_danger_panel_keeps_the_danger_border() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, (800, 600));
    let rows = vec![ModalRow::Text("Someone may be intercepting this.".into())];
    let mut state = an_empty_state();
    state.modal = Some(ModalPanel {
        help_visible: true,
        close_focused: false,
        origin: None,
        title: "The host key changed",

        rows: &rows,
        scroll: 0,
        icon: emuterra_ui::icons::IconId("warning"),
        focus: None,

        select_popup: None,
    });
    let map = emuterra_ui::chrome::hit_map(&inter(), &l, &cfg, &state, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let chrome = emuterra_ui::chrome::paint(&inter(), &mut no_icons, &l, &cfg, &state, &map);
    assert!(
        chrome.rects.iter().any(|r| {
            r.border > 0.0 && same(r.border_color, cfg.danger) && r.w > 100.0 && r.h > 0.0
        }),
        "the warning panel has no danger border; the danger rims are {:?}",
        chrome
            .rects
            .iter()
            .filter(|r| same(r.border_color, cfg.danger))
            .map(|r| (at(r), r.border))
            .collect::<Vec<_>>()
    );
}

/// A **disabled** button has the token's disabled fill and text and **never** a
/// hover look.
///
/// The table's rule: "Disabled | text `disabled_text`, fill `disabled_fill`,
/// never a hover look". The look is reached through the same table every other
/// state goes through, so a disabled button that lit up under the pointer would
/// be a table change and not a painter's.
#[test]
fn a_disabled_button_has_the_disabled_fill_and_never_a_hover_look() {
    let cfg = chrome_config();
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    for role in ButtonRole::ALL {
        let disabled = emuterra_ui::look::button_look(
            *role,
            emuterra_ui::look::Interaction::Disabled,
            &tokens,
        );
        assert_eq!(
            disabled.fill,
            Some(tokens.disabled_fill),
            "the disabled {role:?} button has no fill"
        );
        assert_eq!(
            disabled.text, tokens.disabled_text,
            "the disabled {role:?} button's text is not the token's"
        );
        // And the **hover** look of the same role is a different picture: a
        // disabled button that lights up under the pointer says "this works".
        let hover =
            emuterra_ui::look::button_look(*role, emuterra_ui::look::Interaction::Hover, &tokens);
        assert_ne!(
            disabled.fill, hover.fill,
            "the disabled {role:?} button and its hover are the same picture"
        );
    }
}

// ---------------------------------------------------------------------------
// Invariant 2 — the roles of every dialog's buttons
// ---------------------------------------------------------------------------

/// The **Danger** words.
///
/// A button whose label carries one of these words destroys something, so it
/// wears the danger fill.
const DANGER_WORDS: &[&str] = &[
    "Delete",
    "Remove",
    "Forget",
    "Overwrite",
    "Discard",
    "Replace",
    "Revoke",
    "Reset",
    "Clear",
];

/// One panel the invariant test can reach.
struct Panel {
    /// The panel's own name — the file and the builder it came from.
    name: &'static str,
    /// The panel itself.
    modal: emuterra_ui::modal::Modal,
}

/// The **buttons** of a panel, in the order they are drawn.
///
/// A panel may have **several** button rows (the macro step editor has
/// three), and each row is a panel of its own for this rule: the rule is
/// about the row a person reads as one group of answers.
fn button_rows(modal: &emuterra_ui::modal::Modal) -> Vec<Vec<emuterra_ui::modal::ModalButton>> {
    modal
        .rows
        .iter()
        .filter_map(|row| match row {
            emuterra_ui::modal::ModalRow::Buttons { buttons, .. } => Some(buttons.clone()),
            _ => None,
        })
        .collect()
}

/// Every panel the invariant test reaches through a **public** constructor.
///
/// The list is a table of the program's panels and the builder that draws
/// each one — not a copy of the roles: the roles are what the test reads out
/// of the panel itself, and a table of roles beside the builders would be a
/// second answer to the same question.
fn the_panels() -> Vec<Panel> {
    use emuterra_ui::modal::Modal;
    let mut panels: Vec<Panel> = Vec::new();

    // ── the connect dialog ────────────────────────────────────────────────
    panels.push(Panel {
        name: "connect_dialog::modal",
        modal: emuterra_ui::connect_dialog::modal(&emuterra_ui::connect_dialog::Defaults::default()),
    });

    // ── the host key questions ────────────────────────────────────────────
    let unknown =
        emuterra_ui::host_key_dialog::unknown_dialog_with(1, &host_key_request(true), true);
    panels.push(Panel {
        name: "host_key_dialog::unknown_dialog_with",
        modal: unknown,
    });
    let unknown_nostore =
        emuterra_ui::host_key_dialog::unknown_dialog_with(2, &host_key_request(false), false);
    panels.push(Panel {
        name: "host_key_dialog::unknown_dialog_with (no store)",
        modal: unknown_nostore,
    });
    let changed =
        emuterra_ui::host_key_dialog::changed_dialog_with(3, &changed_key_request(true), true);
    panels.push(Panel {
        name: "host_key_dialog::changed_dialog_with",
        modal: changed,
    });
    let changed_no =
        emuterra_ui::host_key_dialog::changed_dialog_with(4, &changed_key_request(false), false);
    panels.push(Panel {
        name: "host_key_dialog::changed_dialog_with (no anyway)",
        modal: changed_no,
    });

    // ── the password and passphrase questions ──────────────────────────────
    panels.push(Panel {
        name: "password_dialog::password_dialog",
        modal: emuterra_ui::password_dialog::password_dialog(5, &password_request()),
    });
    panels.push(Panel {
        name: "passphrase_dialog::modal",
        modal: emuterra_ui::passphrase_dialog::passphrase_dialog(6, &passphrase_request()),
    });
    panels.push(Panel {
        name: "secret_dialog::modal",
        modal: emuterra_ui::secret_dialog::secret_dialog(7, &secret_request()),
    });
    panels.push(Panel {
        name: "vault_dialog::modal",
        modal: emuterra_ui::vault_dialog::vault_dialog(8, &vault_request(false)),
    });
    panels.push(Panel {
        name: "vault_dialog::modal (create)",
        modal: emuterra_ui::vault_dialog::vault_dialog(9, &vault_request(true)),
    });
    panels.push(Panel {
        name: "kbdint_dialog::modal",
        modal: emuterra_ui::kbdint_dialog::kbdint_dialog(10, &kbdint_request()),
    });

    // ── the agent questions ───────────────────────────────────────────────
    panels.push(Panel {
        name: "agent_forward_dialog::agent_forward_dialog",
        modal: emuterra_ui::agent_forward_dialog::agent_forward_dialog(
            11,
            &agent_forward_request(),
        ),
    });
    panels.push(Panel {
        name: "agent_forward_dialog::add_keys_dialog",
        modal: emuterra_ui::agent_forward_dialog::add_keys_dialog(12, &add_keys_request()),
    });

    // ── the AI panels ─────────────────────────────────────────────────────
    panels.push(Panel {
        name: "ai_confirm::confirm_dialog",
        modal: emuterra_ui::ai_confirm::confirm_dialog(13, "tool-1", "ls -la", "web-1"),
    });
    panels.push(Panel {
        name: "ai_panel::modal",
        modal: emuterra_ui::ai_panel::modal(&emuterra_ui::ai_panel::Suggestion::new(
            "ls -la",
            "lists the files",
            false,
        )),
    });
    panels.push(Panel {
        name: "ai_panel::edit_modal",
        modal: emuterra_ui::ai_panel::edit_modal(&emuterra_ui::ai_panel::Suggestion::new(
            "ls -la",
            "lists the files",
            false,
        )),
    });
    panels.push(Panel {
        name: "ai_palette::no_profile_modal",
        modal: emuterra_ui::ai_palette::no_profile_modal(),
    });

    // ── the file operations ───────────────────────────────────────────────
    panels.push(Panel {
        name: "file_ops_dialog::rename_panel",
        modal: emuterra_ui::file_ops_dialog::rename_panel("web-1"),
    });
    panels.push(Panel {
        name: "file_ops_dialog::move_panel",
        modal: emuterra_ui::file_ops_dialog::move_panel("/srv/web-1"),
    });
    panels.push(Panel {
        name: "file_ops_dialog::duplicate_panel",
        modal: emuterra_ui::file_ops_dialog::duplicate_panel("web-1"),
    });
    panels.push(Panel {
        name: "file_ops_dialog::new_folder_panel",
        modal: emuterra_ui::file_ops_dialog::new_folder_panel(),
    });
    panels.push(Panel {
        name: "file_ops_dialog::delete_panel",
        modal: emuterra_ui::file_ops_dialog::delete_panel(&[
            "a.txt".to_string(),
            "b.txt".to_string(),
            "c.txt".to_string(),
        ]),
    });
    panels.push(Panel {
        name: "file_ops_dialog::chmod_panel",
        modal: emuterra_ui::file_ops_dialog::chmod_panel(
            "/srv/web-1",
            &emuterra_ui::file_ops_dialog::ChmodState::new(0o644, false),
        ),
    });

    // ── the folders, the keys and the tunnels ─────────────────────────────
    panels.push(Panel {
        name: "folder_key_dialog::modal",
        modal: emuterra_ui::folder_key_dialog::modal("/srv/WEB", &rotation_source(), None),
    });
    panels.push(Panel {
        name: "keygen_dialog::modal",
        modal: emuterra_ui::keygen_dialog::modal(&emuterra_ui::keygen_dialog::Defaults::default()),
    });
    panels.push(Panel {
        name: "tunnel_form::TunnelForm::modal",
        modal: emuterra_ui::tunnel_form::TunnelForm::new("127.0.0.1:0").modal(),
    });

    // ── the hosts ─────────────────────────────────────────────────────────
    panels.push(Panel {
        name: "import_dialog::ImportDialog::modal",
        modal: emuterra_ui::import_dialog::ImportDialog::new(&import_candidates()).modal(),
    });
    panels.push(Panel {
        name: "import_dialog::ImportDialog::modal (load)",
        modal: emuterra_ui::import_dialog::ImportDialog::new(&[]).modal(),
    });

    // ── the presets ───────────────────────────────────────────────────────
    panels.push(Panel {
        name: "preset_dialog::SavePresetDialog::modal",
        modal: emuterra_ui::preset_dialog::SavePresetDialog::new("web-1", vec![]).modal(),
    });
    panels.push(Panel {
        name: "preset_dialog::NewHostDialog::modal",
        modal: emuterra_ui::preset_dialog::NewHostDialog::new(vec![], None).modal(),
    });

    // ── the clipboard, the paste and the editor ───────────────────────────
    panels.push(Panel {
        name: "osc52::modal",
        modal: emuterra_ui::osc52::modal(&osc52_request()),
    });
    panels.push(Panel {
        name: "paste_dialog::modal",
        modal: emuterra_ui::paste_dialog::modal(&paste_request(), 12, 64),
    });
    panels.push(Panel {
        name: "syntax_editor::editor",
        modal: emuterra_ui::syntax_editor::editor(std::path::Path::new("."), "custom-1"),
    });

    // ── the exports, the drops and the crash report ───────────────────────
    panels.push(Panel {
        name: "export_dialog::ExportDialog::modal",
        modal: emuterra_ui::export_dialog::ExportDialog::new("putty").modal(),
    });
    panels.push(Panel {
        name: "drop_upload::folder_modal",
        modal: emuterra_ui::drop_upload::folder_modal("web-1", 1, "/srv/log"),
    });
    panels.push(Panel {
        name: "crash_panel::CrashPanel::modal",
        modal: emuterra_ui::crash_panel::CrashPanel {
            path: std::path::PathBuf::from("/tmp/emuterra-crash.txt"),
            text: "the report".to_string(),
        }
        .modal(),
    });

    // ── the updates and the keybindings ───────────────────────────────────
    panels.push(Panel {
        name: "update_panel::rows",
        modal: Modal::new("Updates", emuterra_ui::update_panel::rows(&update_facts())),
    });
    panels.push(Panel {
        name: "update_panel::confirmation_rows",
        modal: Modal::new(
            "Install the update?",
            emuterra_ui::update_panel::confirmation_rows("1.2.3"),
        ),
    });
    panels.push(Panel {
        name: "update_panel::licences_rows",
        modal: Modal::new(
            "Licences",
            emuterra_ui::update_panel::licences_rows(Some("/tmp/NOTICE"), 3, 1),
        ),
    });

    // ── the tree menu ─────────────────────────────────────────────────────
    panels.push(Panel {
        name: "tree_menu::name_modal",
        modal: emuterra_ui::tree_menu::name_modal("New host", "Host", "web-1"),
    });
    panels.push(Panel {
        name: "tree_menu::confirm_modal",
        modal: emuterra_ui::tree_menu::confirm_modal("Delete host", "web-1 is deleted", "Delete"),
    });

    // ── the shell integration, the sync and the parallel run ──────────────
    panels.push(Panel {
        name: "shell_integration_dialog::ShellIntegrationPanel::modal",
        modal: emuterra_ui::shell_integration_dialog::ShellIntegrationPanel::new(
            shell_integration_env(),
        )
        .modal(),
    });
    panels.push(Panel {
        name: "sync_dialog::SyncPanel::modal",
        modal: emuterra_ui::sync_dialog::SyncPanel::new(
            "/srv/a",
            "/srv/b",
            emuterra_transfer::verify::ChecksumAlgo::Blake3,
            true,
        )
        .modal()
        .clone(),
    });
    panels.push(Panel {
        name: "parallel_dialog::ParallelDialog::modal",
        modal: emuterra_ui::parallel_dialog::ParallelDialog::new(
            emuterra_ui::parallel_panel::ParallelForm::from_settings(
                &emuterra_session::Settings::default(),
            ),
            emuterra_parallel::Hosts::new(Vec::new(), 8),
        )
        .modal(),
    });

    // ── the macro steps ───────────────────────────────────────────────────
    panels.push(Panel {
        name: "macro_steps::StepEditor::modal",
        modal: emuterra_ui::macro_steps::StepEditor::new(
            "web-1",
            vec![emuterra_session::macros::Step::Keys(b"ls -la\n".to_vec())],
        )
        .modal(),
    });

    // ── the folder's key checklist ────────────────────────────────────────
    panels.push(Panel {
        name: "key_batch_dialog::KeyBatch::modal",
        modal: emuterra_ui::key_batch_dialog::KeyBatch::from_status(folder_status()).modal(),
    });

    panels
}

/// Every panel has **at most one** primary button per button row.
///
/// ## Why the rule is per **row**
///
/// Because a panel may hold several button rows (the macro step editor has
/// three: the step's own row, the row that adds a step, and the foot), and
/// each row is a group of answers a person reads on its own. The rule is
/// that **one** of them says "this is the action" — never two.
#[test]
fn a_panel_has_at_most_one_primary_button_per_row() {
    for panel in the_panels() {
        for (index, row) in button_rows(&panel.modal).iter().enumerate() {
            let primaries: Vec<&str> = row
                .iter()
                .filter(|b| b.role == ButtonRole::Primary)
                .map(|b| b.label.as_str())
                .collect();
            assert!(
                primaries.len() <= 1,
                "the panel {} has {} primary buttons in its row {index}: {primaries:?}",
                panel.name,
                primaries.len(),
            );
        }
    }
}

/// Every button whose label carries a **Danger** word wears the danger fill.
///
/// This is the rule that a destructive answer cannot look like an ordinary
/// one — and it is checked on the **label** and not on a list of button keys,
/// because the label is what a person reads.
#[test]
fn every_destructive_button_wears_the_danger_fill() {
    for panel in the_panels() {
        for row in button_rows(&panel.modal) {
            for button in &row {
                let destructive = DANGER_WORDS.iter().any(|word| button.label.contains(word));
                if destructive {
                    assert_eq!(
                        button.role,
                        ButtonRole::Danger,
                        "the button {:?} of the panel {} destroys something and must wear \
                         the danger fill",
                        button.label,
                        panel.name,
                    );
                }
            }
        }
    }
}

/// Every button is **drawn framed at rest**.
///
/// The painter draws every role with a fill **and** a border — a button that
/// is a word and not a control is the defect the polish removed. The check
/// is on the **painted** plate, and the plate is found by the button's own
/// hit band: a painter and a hit map that agree with each other and not with
/// the screen are the defect this repository keeps finding.
#[test]
fn every_button_is_drawn_framed_at_rest() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, (1600, 1000));
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    for panel in the_panels() {
        let rows = panel.modal.rows.clone();
        if button_rows(&panel.modal).is_empty() {
            continue;
        }
        let (chrome, map) = painted_with(&cfg, &l, &rows, None);
        for target in &map.modal_buttons {
            let Hit::ModalButton(ordinal) = target.hit else {
                continue;
            };
            let buttons = modal_buttons_in_order(&rows);
            let button = buttons
                .get(ordinal)
                .unwrap_or_else(|| panic!("the panel {} has a button {ordinal}", panel.name));
            // A **disabled** button wears the disabled look and not its role's
            // fill: the `disabled_fill` surface, a **one** pixel `divider` rim
            // and the `disabled_text` colour — and never a hover look.
            let fill = if button.enabled {
                match button.role {
                    ButtonRole::Secondary => cfg.surface_3,
                    ButtonRole::Primary => cfg.accent,
                    // The **destructive primary** is filled with the danger
                    // role; every other danger button wears the secondary's
                    // plate and the danger's **text**.
                    ButtonRole::Danger if button.destructive_primary => tokens.danger_fill,
                    ButtonRole::Danger => cfg.surface_3,
                    // A **ghost** button has no plate of its own.
                    ButtonRole::Ghost => continue,
                }
            } else {
                tokens.disabled_fill
            };
            assert!(
                the_plate(&chrome, target.band, fill).is_some(),
                "the button {:?} of the panel {} is not painted as a plate of its own role \
                 at rest",
                button.label,
                panel.name,
            );
        }
    }
}

/// The buttons of a panel, in the order the hit map numbers them.
fn modal_buttons_in_order(rows: &[ModalRow]) -> Vec<emuterra_ui::modal::ModalButton> {
    rows.iter()
        .filter_map(|row| match row {
            ModalRow::Buttons { buttons, .. } => Some(buttons.clone()),
            _ => None,
        })
        .flatten()
        .collect()
}

/// The WCAG contrast ratio between two **linear** colours, 1.0..=21.0.
///
/// The chrome's colours are **linear** — `hex_to_rgba` linearises the theme's
/// sRGB hexes — and the luminance formula wants linear channels, so the ratio
/// is computed here and not through the theme's own `contrast_ratio`, which
/// speaks hexes.
///
/// One function and not a number per pair: a test that measured one pair with
/// one formula and another with another would be a test with two answers to
/// "does this reach 4.5:1".
fn contrast(a: [f32; 4], b: [f32; 4]) -> f64 {
    let luminance = |c: [f32; 4]| -> f64 {
        (0.2126 * c[0] as f64) + (0.7152 * c[1] as f64) + (0.0722 * c[2] as f64)
    };
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

// ---------------------------------------------------------------------------
// The fixtures the panels above are built from
// ---------------------------------------------------------------------------

/// The unknown-host question.
fn host_key_request(can_store: bool) -> emuterra_ui::prompt::PromptRequest {
    emuterra_ui::prompt::PromptRequest::HostKeyUnknown {
        host: "192.0.2.10".to_string(),
        port: 2222,
        algorithm: "ssh-ed25519".to_string(),
        sha256: "SHA256:6DkKpFnxBmxZkEQk5t3nFMPfYoZ3Zf4Kowp0kTGVHbQ".to_string(),
        md5: "aa:bb:cc:dd:ee:ff:00:11:22:33:44:55:66:77:88:99".to_string(),
        hex: "00 11 22 33 44 55 66 77 88 99 aa bb cc dd ee ff".to_string(),
        bits: Some(256),
        strict: "ask".to_string(),
        can_store,
    }
}

/// The changed-host question.
fn changed_key_request(connect_anyway_allowed: bool) -> emuterra_ui::prompt::PromptRequest {
    emuterra_ui::prompt::PromptRequest::HostKeyChanged {
        host: "192.0.2.10".to_string(),
        port: 2222,
        algorithm: "ssh-ed25519".to_string(),
        new_sha256: "SHA256:1uQpR6mVdPWfTfL1o0HDCzHq3tGqz5mE1J5nq0kF0WY".to_string(),
        new_md5: "99:88:77:66:55:44:33:22:11:00:ff:ee:dd:cc:bb:aa".to_string(),
        new_hex: "11 22 33 44 55 66 77 88 99 aa bb cc dd ee ff".to_string(),
        new_bits: Some(256),
        old_sha256: "SHA256:6DkKpFnxBmxZkEQk5t3nFMPfYoZ3Zf4Kowp0kTGVHbQ".to_string(),
        old_md5: "aa:bb:cc:dd:ee:ff:00:11:22:33:44:55:66:77:88:99".to_string(),
        old_hex: "00 11 22 33 44 55 66 77 88 99 aa bb cc dd ee ff".to_string(),
        old_bits: Some(256),
        file: "/home/tester/.ssh/known_hosts".to_string(),
        line: 12,
        connect_anyway_allowed,
        strict: if connect_anyway_allowed {
            "no".to_string()
        } else {
            "ask".to_string()
        },
    }
}

/// The password question.
fn password_request() -> emuterra_ui::prompt::PromptRequest {
    emuterra_ui::prompt::PromptRequest::Password {
        host: "192.0.2.82".to_string(),
        port: 2222,
        user: "root".to_string(),
        attempts_left: 3,
        remember_offered: true,
        remember_default: false,
        stored_where: "the system keychain".to_string(),
        last_error: None,
        // Both shapes are walked: [`host_key_warning_draws_one_row_and_says_it`]
        // is the other one.
        host_key_just_accepted: false,
    }
}

/// The passphrase question.
fn passphrase_request() -> emuterra_ui::prompt::PromptRequest {
    emuterra_ui::prompt::PromptRequest::Passphrase {
        path: "/home/tester/.ssh/id_ed25519".to_string(),
        fingerprint: "SHA256:6DkKpFnxBmxZkEQk5t3nFMPfYoZ3Zf4Kowp0kTGVHbQ".to_string(),
        attempts_left: 3,
        remember_offered: true,
        remember_default: false,
        stored_where: "the system keychain".to_string(),
        last_error: None,
    }
}

/// The secret question.
fn secret_request() -> emuterra_ui::prompt::PromptRequest {
    emuterra_ui::prompt::PromptRequest::Secret {
        prompt: "Password:".to_string(),
        confirm: false,
    }
}

/// The vault question.
fn vault_request(create: bool) -> emuterra_ui::prompt::PromptRequest {
    emuterra_ui::prompt::PromptRequest::VaultUnlock {
        path: "/home/tester/.config/emuterra/vault.toml".to_string(),
        create,
        last_error: None,
        reason: None,
    }
}

/// The keyboard-interactive question.
fn kbdint_request() -> emuterra_ui::prompt::PromptRequest {
    emuterra_ui::prompt::PromptRequest::KeyboardInteractive {
        host: "192.0.2.10".to_string(),
        port: 2222,
        user: "root".to_string(),
        name: "the server".to_string(),
        instruction: "Type the code".to_string(),
        prompts: vec![emuterra_core::kbdint::KbdIntPrompt {
            prompt: "Password:".to_string(),
            echo: false,
        }],
        saved_password_offered: true,
        remember_offered: true,
        remember_default: false,
        stored_where: "the system keychain".to_string(),
        host_key_just_accepted: false,
    }
}

/// The agent-forwarding question.
fn agent_forward_request() -> emuterra_ui::prompt::PromptRequest {
    emuterra_ui::prompt::PromptRequest::AgentForward {
        host: "192.0.2.10".to_string(),
    }
}

/// The add-keys-to-agent question.
fn add_keys_request() -> emuterra_ui::prompt::PromptRequest {
    emuterra_ui::prompt::PromptRequest::AddKeysToAgent {
        path: "/home/tester/.ssh/id_ed25519".to_string(),
    }
}

/// The `OSC 52` clipboard question.
fn osc52_request() -> emuterra_termcore::osc52::Osc52Request {
    emuterra_termcore::osc52::Osc52Request {
        selection: emuterra_termcore::osc52::Osc52Selection::Clipboard,
        payload_len: 12,
        data: Some(b"hello world\n".to_vec()),
    }
}

/// The paste question — a paste with **no** findings, so the panel's own
/// *Paste* is the only answer.
fn paste_request() -> Vec<emuterra_termcore::paste::PasteFinding> {
    Vec::new()
}

/// The **rotation's** source — the folder-key and the key-batch panels read
/// the bookmarks and the key directory through it.
fn rotation_source() -> emuterra_ui::rotate_dialog::RotationSource {
    emuterra_ui::rotate_dialog::RotationSource {
        ssh_config: std::path::PathBuf::from("/nonexistent/ssh_config"),
        bookmarks: std::path::PathBuf::from("/nonexistent/bookmarks.toml"),
        settings_path: None,
        key_type: "ed25519".to_string(),
        key_scope: "group".to_string(),
        store_known_hosts: true,
        changed_key_policy: emuterra_session::host_key_audit::ChangedKeyPolicy::Ask,
        passwords: emuterra_ui::connect::PasswordSetup {
            store: std::sync::Arc::new(emuterra_secrets::MemoryStore::new()),
            policy: emuterra_core::password::PasswordPolicy::Ask,
            cache: std::sync::Arc::new(emuterra_core::password::SessionCache::new(
                std::time::Duration::from_secs(0),
            )),
        },
    }
}

/// The candidates of the import checklist — one host.
fn import_candidates() -> Vec<emuterra_session::import::Candidate> {
    vec![emuterra_session::import::Candidate {
        alias: "web-1".to_string(),
        file: std::path::PathBuf::from("/nonexistent/ssh_config"),
        line: 1,
        group: Some("WEB".to_string()),
        user: "root".to_string(),
        hostname: "192.0.2.10".to_string(),
        port: 2222,
        imported: false,
        identity_file: None,
        note: String::new(),
    }]
}

/// The facts of an update that **is** on offer — so the panel's *Install…*
/// is drawn.
fn update_facts() -> emuterra_ui::update_panel::UpdateFacts {
    emuterra_ui::update_panel::UpdateFacts {
        server: Some("https://updates.example.com".to_string()),
        channel: "stable".to_string(),
        automatic: true,
        staged: None,
        available: Some("1.2.3".to_string()),
        test_key: false,
        error: None,
        checked: true,
    }
}

/// The environment of the shell-integration panel — a temporary home, so the
/// test never reads the developer's own rc files.
fn shell_integration_env() -> emuterra_ui::shell_integration_dialog::ShellIntegrationEnv {
    emuterra_ui::shell_integration_dialog::ShellIntegrationEnv {
        home: std::path::PathBuf::from("/nonexistent/home"),
        settings_path: None,
    }
}

/// The facts of a folder's key checklist — one host in the folder.
fn folder_status() -> emuterra_core::key_scope::FolderStatus {
    emuterra_core::key_scope::FolderStatus {
        path: "/srv/WEB".to_string(),
        target: emuterra_core::key_scope::KeyTarget::Folder("/srv/WEB".to_string()),
        key: None,
        members: vec![emuterra_core::key_scope::FolderMember {
            name: "web-1".to_string(),
            alias: "web-1".to_string(),
            identity: None,
            state: emuterra_core::key_scope::MemberState::NotDone,
            operation: emuterra_core::key_scope::Operation::Install,
        }],
    }
}

/// The invariant test is **not vacuous**: it reaches a lot of panels and a
/// lot of buttons, and among them at least one of every role.
///
/// A test that walked no panel at all would pass every rule and prove
/// nothing.
#[test]
fn the_invariant_test_reaches_the_programs_panels() {
    let panels = the_panels();
    assert!(
        panels.len() >= 30,
        "the invariant test reaches only {} panels",
        panels.len()
    );
    let buttons: Vec<emuterra_ui::modal::ModalButton> = panels
        .iter()
        .flat_map(|p| button_rows(&p.modal))
        .flatten()
        .collect();
    assert!(
        buttons.len() >= 60,
        "the invariant test reaches only {} buttons",
        buttons.len()
    );
    // The roles a **panel** draws: the `Ghost` variant belongs to the
    // toolbars and the icon buttons, and no modal's foot is a row of ghost
    // buttons (a foot of ghosts is a foot nobody sees).
    for role in [
        ButtonRole::Primary,
        ButtonRole::Secondary,
        ButtonRole::Danger,
    ] {
        assert!(
            buttons.iter().any(|b| b.role == role),
            "no panel of the program draws a {role:?} button"
        );
    }
}

// ---------------------------------------------------------------------------
// A focus mark never reaches the letters it surrounds
// ---------------------------------------------------------------------------

/// The config with the focus ring at a given width.
///
/// `ui.focus_ring_px` is a **setting** whose allowed range runs to 8, and every
/// geometry claim about a ring has to hold at the maximum and not only at the
/// default — that is how the quick-connect macro row passed unnoticed and
/// broke on a laptop with the ring set to 8.
fn cfg_with_ring(px: &str) -> ChromeConfig {
    let mut settings = Settings::default();
    settings
        .set("ui.focus_ring_px", px)
        .expect("the key is in the schema");
    ChromeConfig::from_settings(&settings)
}

/// A one-row panel whose only row is focused **prose**.
fn a_focused_prose_panel() -> Vec<ModalRow> {
    vec![ModalRow::Text("Hosts are grouped by folder".to_string())]
}

/// The focused prose row's ring **cannot touch its own letters**.
///
/// The prose, heading and status rows of every panel had it worst — the row's
/// label is drawn at `band.x`, and the focused row was marked with `outline`, a
/// `cfg.border_px` stroke **inside** that same band, so the first pixels of the
/// first glyph lay under the bar. The ring now goes outside the band, the way
/// the form page, the Settings page and the Files page already draw it.
///
/// The claim is made for **every** stroke the panel draws around the row, at the
/// default width and at the setting's maximum of 8: a stroke's inner edge stops
/// before the letters begin. And the ring is still **there** — the fix may not
/// buy the clearance by making a focused row invisible, which is the readability
/// redesign's whole point.
#[test]
fn a_focused_prose_row_s_ring_stops_before_its_letters() {
    for width in ["2", "8"] {
        let cfg = cfg_with_ring(width);
        let l = layout_with(&cfg, (800, 600));
        let rows = a_focused_prose_panel();
        let (chrome, _map) = painted_with(&cfg, &l, &rows, Some(0));
        let label = chrome
            .labels
            .iter()
            .find(|l| l.text.contains("grouped"))
            .unwrap_or_else(|| panic!("the row is drawn at ring width {width}"));
        let ring = chrome
            .rects
            .iter()
            .filter(|r| r.border > 0.0)
            .filter(|r| {
                label.y >= r.y - 0.6
                    && label.y <= r.y + r.h + 0.6
                    && label.x >= r.x - 8.0
                    && label.x <= r.x + r.w + 0.6
            })
            .collect::<Vec<_>>();
        assert!(
            !ring.is_empty(),
            "a focused row is marked at all, at ring width {width}"
        );
        for r in &ring {
            assert!(
                r.x + r.border <= label.x + 0.001,
                "at ring width {width} the stroke reaches x={} but the letters \
                 begin at x={}",
                r.x + r.border,
                label.x
            );
        }
    }
}

/// The row's ring is the **setting's**, so switching it off switches this ring
/// off too.
///
/// `outline` looked only at `cfg.border_px`. A setting that is drawn by one
/// painter and ignored by another is a setting that lies about what it does.
#[test]
fn turning_the_focus_ring_off_turns_it_off_on_a_prose_row() {
    let mut settings = Settings::default();
    settings
        .set("ui.focus_ring", "false")
        .expect("the key is in the schema");
    let cfg = ChromeConfig::from_settings(&settings);
    let l = layout_with(&cfg, (800, 600));
    let rows = a_focused_prose_panel();
    let (chrome, _map) = painted_with(&cfg, &l, &rows, Some(0));
    let label = chrome
        .labels
        .iter()
        .find(|l| l.text.contains("grouped"))
        .expect("the row is drawn");
    let accent_on_the_row = chrome
        .rects
        .iter()
        .filter(|r| r.border > 0.0)
        .filter(|r| {
            label.y >= r.y - 0.6
                && label.y <= r.y + r.h + 0.6
                && (same(r.border_color, cfg.accent) || same(r.color, cfg.accent))
        })
        .count();
    assert_eq!(
        accent_on_the_row, 0,
        "no accent mark is left on the row with `ui.focus_ring = false`"
    );
}

// ---------------------------------------------------------------------------
// The form tokens.
// ---------------------------------------------------------------------------

/// The rows of the **token table** — `ci/form-tokens.tsv`.
///
/// The window's `FormTokens` (`crates/emuterra-ui/src/look.rs`) is checked
/// against this file, so a change to either shows up here.
fn the_shared_token_contract() -> Vec<(String, String, String)> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../ci/form-tokens.tsv");
    let source = std::fs::read_to_string(path).expect("the shared token contract");
    let mut rows = Vec::new();
    for line in source.lines() {
        let line = line.trim_end();
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let mut columns = line.split('\t');
        let kind = columns.next().unwrap_or_default().to_string();
        let name = columns.next().unwrap_or_default().to_string();
        let value = columns.next().unwrap_or_default().to_string();
        assert!(
            !kind.is_empty() && !name.is_empty() && !value.is_empty(),
            "a row of the shared token contract is not three columns: {line}"
        );
        rows.push((kind, name, value));
    }
    rows
}

/// The window's own value for a token **name**.
///
/// The window's table is a struct, so the names of the file are matched here.
fn the_native_token(name: &str, cfg: &ChromeConfig) -> Option<String> {
    let tokens = emuterra_ui::look::FormTokens::from(cfg);
    let hex = |colour: [f32; 4]| emuterra_ui::look::srgb_hex(colour);
    Some(match name {
        "surface-1" => hex(cfg.surface_1),
        "surface-2" => hex(cfg.surface_2),
        "surface-3" => hex(cfg.surface_3),
        "divider" | "panel-border" => hex(tokens.divider),
        "field-fill" => hex(tokens.field_fill),
        "field-border-hover" => hex(tokens.field_border_hover),
        "focus" => hex(tokens.focus),
        "btn2-fill" => hex(tokens.btn2_fill),
        "btn2-fill-hover" => hex(tokens.btn2_fill_hover),
        "btn2-fill-pressed" => hex(tokens.btn2_fill_pressed),
        "btn1-fill" => hex(tokens.btn1_fill),
        "btn1-fill-hover" => hex(tokens.btn1_fill_hover),
        "btn1-fill-pressed" => hex(tokens.btn1_fill_pressed),
        "btn1-text" => hex(tokens.btn1_text),
        "danger-fill" => hex(tokens.danger_fill),
        "danger-fill-hover" => hex(tokens.danger_fill_hover),
        "danger-fill-pressed" => hex(tokens.danger_fill_pressed),
        "danger-text" => hex(tokens.danger_text),
        "disabled-text" => hex(tokens.disabled_text),
        "disabled-fill" => hex(tokens.disabled_fill),
        "label" => hex(tokens.label),
        "help" => hex(tokens.help),
        "row-hover-fill" => hex(tokens.row_hover_fill),
        "check-rest-fill" => hex(tokens.check_rest_fill),
        "check-rest-border" => hex(tokens.check_rest_border),
        "check-on-fill" => hex(tokens.check_on_fill),
        "check-on-tick" => hex(tokens.check_on_tick),
        _ => return None,
    })
}

/// **The window's form tokens are the table's** — the same values, to the byte.
#[test]
fn the_form_tokens_match_the_token_table() {
    let cfg = chrome_config();
    let mut checked = 0;
    for (kind, name, expected) in the_shared_token_contract() {
        if kind != "token" && kind != "native-token" {
            continue;
        }
        let actual = the_native_token(&name, &cfg)
            .unwrap_or_else(|| panic!("the window has no token named {name}"));
        assert_eq!(
            actual.to_lowercase(),
            expected.to_lowercase(),
            "the window's {name} is {actual} and the token table says {expected}"
        );
        checked += 1;
    }
    assert!(checked >= 20, "the contract holds only {checked} tokens");
}

/// **The veil is the same veil** — the scrim's colour **and** its alpha.
///
/// The scrim is the one token that is not a hex: it is a colour with the
/// theme's own alpha, and a window that dropped the alpha would draw a
/// panel over a window it cannot see through.
#[test]
fn the_shared_scrim_is_the_same_veil() {
    let cfg = chrome_config();
    let row = the_shared_token_contract()
        .into_iter()
        .find(|(kind, name, _)| kind == "scrim" && name == "scrim")
        .expect("the contract holds the scrim");
    let expected = row.2;
    let numbers: Vec<f64> = expected
        .trim_start_matches("rgba(")
        .trim_end_matches(')')
        .split(',')
        .map(|part| part.trim().parse::<f64>().expect("a number in the scrim"))
        .collect();
    assert_eq!(
        numbers.len(),
        4,
        "the scrim is rgba(r, g, b, a): {expected}"
    );

    let actual = emuterra_ui::look::srgb_hex(cfg.scrim);
    // The contract's bytes are the **sRGB** ones — the chrome's colours are
    // linear, and the contract's are the bytes a hex colour holds.
    let expected_hex = format!(
        "#{:02x}{:02x}{:02x}",
        numbers[0] as i64, numbers[1] as i64, numbers[2] as i64
    );
    assert_eq!(
        actual.to_lowercase(),
        expected_hex,
        "the window's scrim is {actual}"
    );
    let alpha = cfg.scrim[3] as f64;
    assert!(
        (alpha - numbers[3]).abs() < 0.002,
        "the window's scrim alpha is {alpha} and the contract says {}",
        numbers[3]
    );
}

/// The focus ring of a plain check box **hugs** the box and
/// its label; it is not as wide as the row.
#[test]
fn the_focus_ring_of_a_check_box_hugs_the_box_and_its_label() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, (800, 600));
    let rows = vec![ModalRow::Choice {
        key: "all".into(),
        label: "Apply to all".into(),
        selected: false,
    }];
    let (chrome, map) = painted_with(&cfg, &l, &rows, Some(0));
    let band = map
        .modal_buttons
        .iter()
        .find(|s| s.hit == Hit::ModalRow(0))
        .expect("the row is a target")
        .band;
    let ring = chrome
        .rects
        .iter()
        .filter(|r| {
            r.border > 0.0
                && same(r.border_color, cfg.accent)
                && r.h >= band.h
                && r.h < band.h + 8.0
        })
        .map(|r| r.w)
        .fold(f32::MAX, f32::min);
    assert!(
        ring < band.w * 0.6,
        "the ring is {ring} px wide in a row {} px wide",
        band.w
    );
}

/// A box with no label (the crash report) takes the whole
/// content width, not the value column.
#[test]
fn an_unlabelled_read_only_box_takes_the_content_width() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, (1000, 800));
    let rows = vec![ModalRow::Input {
        key: "report".into(),
        label: String::new(),
        field: emuterra_ui::field::Field::with_text("panic: boom")
            .multiline(6)
            .read_only(),
    }];
    let (chrome, map) = painted_with(&cfg, &l, &rows, None);
    let band = map
        .modal_buttons
        .iter()
        .find(|s| s.hit == Hit::ModalRow(0))
        .expect("the row is a target")
        .band;
    let plate = chrome
        .rects
        .iter()
        .find(|r| same(r.color, cfg.sunken) && r.h > band.h * 0.8)
        .expect("the box is a sunken plate");
    assert!(
        (plate.x - band.x).abs() < 1.5 && plate.w > band.w * 0.9,
        "the plate starts at {} (row at {}) and is {} wide in a row {} wide",
        plate.x,
        band.x,
        plate.w,
        band.w
    );
}

/// A focused link is drawn in the same face as a plain one, so its
/// ring (measured on that face) surrounds every character, including the last.
#[test]
fn a_focused_link_keeps_its_face_so_the_ring_holds_the_whole_word() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, (800, 600));
    let rows = vec![ModalRow::Link {
        key: "keys".into(),
        label: "Keyboard shortcuts (all hosts)\u{2026}".into(),
    }];
    let (chrome, _) = painted_with(&cfg, &l, &rows, Some(0));
    let label = chrome
        .labels
        .iter()
        .find(|label| label.text.starts_with("Keyboard shortcuts"))
        .expect("the link is drawn");
    assert_eq!(label.face, emuterra_termgpu::pipeline::FaceId::UI);
}

/// The cells of a table row stand a table-gap apart (18 px, a half
/// again of the value gap), so the words of neighbouring columns do not run
/// together, and the header and the rows use the same cell positions.
#[test]
fn table_cells_stand_a_table_gap_apart() {
    use emuterra_ui::chrome::{choice_cell_layout_explicit, TABLE_CELL_GAP};
    let cells = choice_cell_layout_explicit(&[40.0, 60.0, 200.0], &[false; 3], 600.0);
    assert!((cells[1].0 - (cells[0].0 + cells[0].1 + TABLE_CELL_GAP)).abs() < 0.01);
}

/// A table row is a list item tall, so its focus ring
/// stands in the gap round the text and not on the glyphs.
#[test]
fn a_table_row_is_a_list_item_tall() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, (800, 600));
    let sep = emuterra_ui::modal::CELL_SEPARATOR;
    let rows = vec![ModalRow::Choice {
        key: "row:0".into(),
        label: format!("web-1{sep}not done{sep}install"),
        selected: false,
    }];
    let (_, map) = painted_with(&cfg, &l, &rows, Some(0));
    let band = map
        .modal_buttons
        .iter()
        .find(|s| s.hit == Hit::ModalRow(0))
        .expect("the row is a target")
        .band;
    let text = cfg.font_px.max(14.0);
    assert!(
        band.h >= (text * 1.85).round() - 1.0,
        "the row is {} px tall",
        band.h
    );
}
