//! One value column in every panel kind. The label column is 168 px growing to
//! 240, every value control (field, secret, select) takes the whole value column, and
//! a help line stands at the value column's x.

use emuterra_session::Settings;
use emuterra_termgpu::pipeline::Chrome;
use emuterra_ui::chrome::{
    self, Band, ChromeConfig, DialogFacts, DialogInteraction, HitMap, Measurer,
};
use emuterra_ui::field::Field;
use emuterra_ui::modal::{Modal, ModalButton, ModalRow, PanelKind, SelectOption};

fn font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn form(label: &str) -> Modal {
    let input = |key: &str, label: &str| ModalRow::Input {
        key: key.into(),
        label: label.into(),
        field: Field::default(),
    };
    Modal::new(
        "Form",
        vec![
            input("alias", label),
            ModalRow::Help("A short description of the field above.".into()),
            ModalRow::select(
                "mode",
                "Mode",
                vec![
                    SelectOption::new("a", "Alpha"),
                    SelectOption::new("b", "Beta"),
                ],
                "a",
            )
            .expect("a select"),
            input("port", "Port"),
            ModalRow::Buttons {
                buttons: vec![ModalButton::new("ok", "OK").primary()],
                selected: 0,
            },
        ],
    )
}

const KINDS: [PanelKind; 6] = [
    PanelKind::Prompt,
    PanelKind::SmallForm,
    PanelKind::Editor,
    PanelKind::Wizard,
    PanelKind::Manager,
    PanelKind::Info,
];

fn check(kind: PanelKind, label: &str) {
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let f = font();
    let m = Measurer::new(&f, cfg.font_px);
    let modal = form(label);
    let facts = DialogFacts {
        modal: &modal,
        icon: emuterra_ui::icons::IconId("help"),
        scroll: 0.0,
        help_visible: true,
        kind,
        title: &modal.title,
    };
    let (w, h) = chrome::dialog_content_size(&m, &cfg, &facts);
    let client = Band {
        x: 0.0,
        y: 0.0,
        w,
        h,
    };
    let mut out = Chrome::plain([0.0; 4], 8.0, 16.0, 200, 100);
    chrome::paint_dialog(
        &m,
        &mut out,
        &cfg,
        client,
        &facts,
        &DialogInteraction::default(),
        &mut emuterra_ui::icons::no_icons(),
    );
    let mut hits = HitMap::blank(0.0, client);
    chrome::hit_dialog(&m, &cfg, &facts, client, &mut hits);
    let l = chrome::dialog_layout(client);
    let geo = chrome::with_dialog_frame(chrome::PanelFrame::Window { client }, kind, || {
        chrome::modal_geometry(&l, &cfg, &m, &modal.title, &modal.rows, 0, None)
    });
    let columns = chrome::input_label_columns(&modal.rows, &m, geo.band.w, &cfg);
    let col = columns[0];
    assert!(
        (168.0 - 0.5..=240.0 + 0.5).contains(&col),
        "{kind:?}: the label column is {col}"
    );
    assert!(columns
        .iter()
        .take(4)
        .filter(|c| **c > 0.0)
        .all(|c| (*c - col).abs() < 0.5));
    // the value controls
    let mut right_edges = Vec::new();
    let mut left_edges = Vec::new();
    for i in [0usize, 2, 3] {
        let band = chrome::modal_row_band(&geo, &cfg, &m, i).expect("on the page");
        let field = match &modal.rows[i] {
            ModalRow::Input { key, label, .. } => {
                chrome::input_layout_in_width_popup(
                    &m,
                    &cfg,
                    &band,
                    emuterra_ui::control_width::kind_for_key(key),
                    label,
                    columns[i],
                    None,
                )
                .field
            }
            _ => chrome::select_layout_in(&m, &cfg, &band, 0.0, columns[i]).field,
        };
        left_edges.push(field.x);
        right_edges.push(field.x + field.w);
        // The port is a number: it keeps the short field.
        let right = if i == 3 {
            field.x + 96.0 * cfg.scale
        } else {
            band.x + band.w
        };
        assert!(
            (field.x + field.w - right).abs() < 0.51,
            "{kind:?} row {i}: the control {field:?} takes the whole value column of {band:?}"
        );
    }
    assert!(
        left_edges.iter().all(|x| (x - left_edges[0]).abs() < 0.51),
        "{kind:?}: {left_edges:?}"
    );
    // the help line stands at the value column
    let help = out
        .labels
        .iter()
        .find(|l| l.text.starts_with("A short description"))
        .unwrap_or_else(|| panic!("{kind:?}: the help line is painted"));
    assert!(
        (help.x - left_edges[0]).abs() < 8.0 + 0.51,
        "{kind:?}: help at {} and the value column at {}",
        help.x,
        left_edges[0]
    );
}

#[test]
fn every_panel_kind_has_one_value_column() {
    for kind in KINDS {
        check(kind, "Alias");
    }
}

#[test]
fn the_label_column_grows_with_the_longest_label_up_to_240() {
    for kind in KINDS {
        check(
            kind,
            "A label that is long enough to want a very wide column indeed",
        );
    }
}

/// A field's own **action** (Browse…, Advanced…) stands in
/// the **value column** directly under its field — and the field's help text
/// comes before the buttons, not after them.
#[test]
fn a_field_action_stands_in_the_value_column_under_its_field() {
    for kind in KINDS {
        let cfg = ChromeConfig::from_settings(&Settings::default());
        let f = font();
        let m = Measurer::new(&f, cfg.font_px);
        let modal = Modal::new(
            "Form",
            vec![
                ModalRow::Input {
                    key: "key".into(),
                    label: "Key".into(),
                    field: Field::default(),
                },
                ModalRow::Help("A group, a host, or a key file.".into()),
                ModalRow::Buttons {
                    buttons: vec![ModalButton::new("browse", "Browse...")],
                    selected: 0,
                },
                ModalRow::Buttons {
                    buttons: vec![ModalButton::new("ok", "OK").primary()],
                    selected: 0,
                },
            ],
        );
        let facts = DialogFacts {
            modal: &modal,
            icon: emuterra_ui::icons::IconId("help"),
            scroll: 0.0,
            help_visible: true,
            kind,
            title: &modal.title,
        };
        let (w, h) = chrome::dialog_content_size(&m, &cfg, &facts);
        let client = Band {
            x: 0.0,
            y: 0.0,
            w,
            h,
        };
        let mut hits = HitMap::blank(0.0, client);
        chrome::hit_dialog(&m, &cfg, &facts, client, &mut hits);
        let l = chrome::dialog_layout(client);
        let geo = chrome::with_dialog_frame(chrome::PanelFrame::Window { client }, kind, || {
            chrome::modal_geometry(&l, &cfg, &m, &modal.title, &modal.rows, 0, None)
        });
        let columns = chrome::input_label_columns(&modal.rows, &m, geo.band.w, &cfg);
        let band = chrome::modal_row_band(&geo, &cfg, &m, 0).expect("the field's row");
        let field = chrome::input_layout_in_width_popup(
            &m,
            &cfg,
            &band,
            emuterra_ui::control_width::kind_for_key("key"),
            "Key",
            columns[0],
            None,
        )
        .field;
        // The inline action is the **first** button of the panel (the foot's
        // OK is the second).
        let spot = hits
            .modal_buttons
            .iter()
            .find(|s| matches!(s.hit, chrome::Hit::ModalButton(0)))
            .unwrap_or_else(|| panic!("{kind:?}: the inline action has no target"));
        assert!(
            (spot.band.x - field.x).abs() < 1.0,
            "{kind:?}: the action stands at {} and the value column at {}",
            spot.band.x,
            field.x
        );
        // The help line comes before the buttons.
        assert!(
            matches!(modal.rows[1], ModalRow::Help(_))
                && matches!(modal.rows[2], ModalRow::Buttons { .. }),
            "{kind:?}: the help is not under the field and before the buttons"
        );
    }
}
