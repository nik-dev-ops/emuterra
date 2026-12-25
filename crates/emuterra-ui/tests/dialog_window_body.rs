//! The body of a dialog window. The panel is the window's client band; the
//! paint, the hit map and the content size are three answers of one geometry.

use emuterra_session::Settings;
use emuterra_termgpu::pipeline::Chrome;
use emuterra_ui::chrome::{
    self, Band, ChromeConfig, DialogFacts, DialogInteraction, Hit, HitMap, Measurer,
};
use emuterra_ui::field::Field;
use emuterra_ui::modal::{Modal, ModalButton, ModalRow, PanelKind, SelectOption};

fn face() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn buttons() -> ModalRow {
    ModalRow::Buttons {
        buttons: vec![
            ModalButton::new("ok", "OK").primary(),
            ModalButton::new("cancel", "Cancel"),
        ],
        selected: 0,
    }
}

/// Six panels of different shapes: a prompt, a form, a confirmation, a select
/// form, a choice form and a text panel.
fn panels() -> Vec<(Modal, PanelKind)> {
    let input = |key: &str, label: &str| ModalRow::Input {
        key: key.into(),
        label: label.into(),
        field: Field::with_text("value"),
    };
    let select = ModalRow::Select {
        key: "mode".into(),
        label: "Mode".into(),
        options: vec![
            SelectOption::new("a", "Alpha"),
            SelectOption::new("b", "Beta"),
        ],
        selected: 0,
    };
    let choice = ModalRow::Choice {
        key: "remember".into(),
        label: "Remember it".into(),
        selected: true,
    };
    vec![
        (
            Modal::new("Name", vec![input("name", "Name"), buttons()]),
            PanelKind::Prompt,
        ),
        (
            Modal::new(
                "Host",
                vec![input("host", "Host"), input("user", "User"), buttons()],
            ),
            PanelKind::SmallForm,
        ),
        (
            Modal::new(
                "Close it?",
                vec![ModalRow::Text("This cannot be undone.".into()), buttons()],
            ),
            PanelKind::Confirm,
        ),
        (
            Modal::new("Mode", vec![select, buttons()]),
            PanelKind::SmallForm,
        ),
        (
            Modal::new("Keep", vec![choice, buttons()]),
            PanelKind::SmallForm,
        ),
        (
            Modal::new(
                "About",
                vec![
                    ModalRow::Text("One line of text.".into()),
                    ModalRow::Text("Another line of text.".into()),
                    buttons(),
                ],
            ),
            PanelKind::Info,
        ),
    ]
}

fn facts<'a>(modal: &'a Modal, kind: PanelKind) -> DialogFacts<'a> {
    DialogFacts {
        modal,
        icon: emuterra_ui::icons::IconId("help"),
        scroll: 0.0,
        help_visible: true,
        kind,
        title: &modal.title,
    }
}

fn inside(outer: &Band, inner: &Band) -> bool {
    inner.x >= outer.x - 0.5
        && inner.y >= outer.y - 0.5
        && inner.x + inner.w <= outer.x + outer.w + 0.5
        && inner.y + inner.h <= outer.y + outer.h + 0.5
}

#[test]
fn hit_and_paint_agree_in_window_frame() {
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let font = face();
    let m = Measurer::new(&font, cfg.font_px);
    for (modal, kind) in panels() {
        let f = facts(&modal, kind);
        let (w, h) = chrome::dialog_content_size(&m, &cfg, &f);
        let client = Band {
            x: 0.0,
            y: 0.0,
            w,
            h,
        };
        let mut chrome_out = Chrome::plain([0.0; 4], 8.0, 16.0, 200, 100);
        let mut icons = emuterra_ui::icons::no_icons();
        chrome::paint_dialog(
            &m,
            &mut chrome_out,
            &cfg,
            client,
            &f,
            &DialogInteraction::default(),
            &mut icons,
        );
        let mut hits = HitMap::blank(0.0, client);
        chrome::hit_dialog(&m, &cfg, &f, client, &mut hits);
        assert!(
            !hits.modal_buttons.is_empty(),
            "`{}`: no targets",
            modal.title
        );
        // Every target is inside the window, and every painted word is inside it.
        for spot in &hits.modal_buttons {
            assert!(
                inside(&client, &spot.band),
                "`{}`: {:?} at {:?} leaves the {client:?} client band",
                modal.title,
                spot.hit,
                spot.band
            );
        }
        for label in &chrome_out.labels {
            assert!(
                label.x >= client.x - 0.5 && label.x <= client.x + client.w + 0.5,
                "`{}`: `{}` is painted outside the window at x {}",
                modal.title,
                label.text,
                label.x
            );
        }
        // Every button the model has is painted as a word inside its own target.
        for (i, button) in modal
            .rows
            .iter()
            .filter_map(|row| match row {
                ModalRow::Buttons { buttons, .. } => Some(buttons),
                _ => None,
            })
            .flatten()
            .enumerate()
        {
            let spot = hits
                .modal_buttons
                .iter()
                .find(|s| matches!(s.hit, Hit::ModalButton(n) if n == i))
                .unwrap_or_else(|| panic!("`{}`: button {i} has no target", modal.title));
            let word = chrome_out
                .labels
                .iter()
                .find(|l| l.text == button.label)
                .unwrap_or_else(|| panic!("`{}`: `{}` is not painted", modal.title, button.label));
            assert!(
                word.x >= spot.band.x - 0.5 && word.x <= spot.band.x + spot.band.w + 0.5,
                "`{}`: `{}` is painted at {} and pressed at {:?}",
                modal.title,
                button.label,
                word.x,
                spot.band
            );
            assert!(
                word.y + 0.5 >= spot.band.y && word.y <= spot.band.y + spot.band.h + 0.5,
                "`{}`: `{}` is painted at y {} and pressed at {:?}",
                modal.title,
                button.label,
                word.y,
                spot.band
            );
        }
    }
}

#[test]
fn window_frame_has_no_close_or_drag_hit() {
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let font = face();
    let m = Measurer::new(&font, cfg.font_px);
    for (modal, kind) in panels() {
        let f = facts(&modal, kind);
        let (w, h) = chrome::dialog_content_size(&m, &cfg, &f);
        let client = Band {
            x: 0.0,
            y: 0.0,
            w,
            h,
        };
        let mut hits = HitMap::blank(0.0, client);
        chrome::hit_dialog(&m, &cfg, &f, client, &mut hits);
        for spot in &hits.modal_buttons {
            assert!(
                !matches!(spot.hit, Hit::ModalClose | Hit::ModalTitleBar),
                "`{}`: the OS frame owns {:?}",
                modal.title,
                spot.hit
            );
        }
        // The panel paints no scrim and no frame line: the first rect is the fill of
        // the whole client band.
        let mut out = Chrome::plain([0.0; 4], 8.0, 16.0, 200, 100);
        let mut icons = emuterra_ui::icons::no_icons();
        chrome::paint_dialog(
            &m,
            &mut out,
            &cfg,
            client,
            &f,
            &DialogInteraction::default(),
            &mut icons,
        );
        let first = out.rects.first().expect("the panel is filled");
        assert!(
            (first.x - client.x).abs() < 0.5
                && (first.w - client.w).abs() < 0.5
                && (first.h - client.h).abs() < 0.5,
            "`{}`: the first rect {first:?} is not the client band",
            modal.title
        );
        assert_eq!(first.border, 0.0, "`{}`: no frame line", modal.title);
    }
}

#[test]
fn content_size_fits_min_size() {
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let font = face();
    let m = Measurer::new(&font, cfg.font_px);
    for (modal, kind) in panels() {
        let f = facts(&modal, kind);
        let (w, h) = chrome::dialog_content_size(&m, &cfg, &f);
        let (min_w, min_h) = kind.min_size();
        // The kind's minimum height holds only for a panel with a rail.
        let has_rail = modal
            .rows
            .iter()
            .any(|row| matches!(row, ModalRow::Nav { .. }));
        assert!(
            w >= min_w * cfg.scale && (!has_rail || h >= min_h * cfg.scale),
            "`{}`: {w}x{h} is below the {kind:?} minimum {min_w}x{min_h}",
            modal.title
        );
        // The content fits its own size: nothing scrolls and every row is visible.
        let client = Band {
            x: 0.0,
            y: 0.0,
            w,
            h,
        };
        let l = chrome::dialog_layout(client);
        let geo = chrome::with_dialog_frame(chrome::PanelFrame::Window { client }, kind, || {
            chrome::modal_geometry(&l, &cfg, &m, &modal.title, &modal.rows, 0, None)
        });
        assert_eq!(
            geo.visible,
            modal.rows.len() - usize::from(geo.foot.is_some()),
            "`{}`: a window sized by its content scrolls",
            modal.title
        );
        assert!(
            (geo.band.w - w).abs() < 0.5 && (geo.band.h - h).abs() < 0.5,
            "`{}`: the panel is {:?} in a {w}x{h} window",
            modal.title,
            geo.band
        );
    }
}
