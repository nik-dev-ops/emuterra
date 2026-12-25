//! The dialog footer. One strip at the panel's bottom with a top rule:
//! the help toggle at its left, an optional status text, then the buttons in the
//! order primary, secondary, cancel last. A confirmation's footer is 72 px, the
//! rest 64 px, and no button is narrower than 96 px.

use emuterra_session::Settings;
use emuterra_termgpu::pipeline::Chrome;
use emuterra_ui::chrome::{
    self, Band, ChromeConfig, DialogFacts, DialogInteraction, Hit, HitMap, Measurer,
};
use emuterra_ui::modal::{button_paint_order, ButtonRole, Modal, ModalButton, ModalRow, PanelKind};

fn face() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn keys(buttons: &[ModalButton]) -> Vec<String> {
    button_paint_order(buttons)
        .into_iter()
        .map(|i| buttons[i].key.clone())
        .collect()
}

#[test]
fn buttons_stand_primary_secondary_cancel_last_for_every_role_mix() {
    let b = |key: &str| ModalButton::new(key, key);
    // primary, secondary, cancel
    assert_eq!(
        keys(&[b("cancel"), b("apply").primary(), b("details")]),
        ["apply", "details", "cancel"]
    );
    // the caller's order of the ordinary ones is kept, cancel moves last
    assert_eq!(
        keys(&[b("ok").primary(), b("cancel"), b("apply")]),
        ["ok", "apply", "cancel"]
    );
    // close is a cancel too
    assert_eq!(
        keys(&[b("close"), b("copy"), b("save").primary()]),
        ["save", "copy", "close"]
    );
    // a destructive primary stands where the primary stands, cancel last
    let delete = ModalButton::new("delete", "Delete").destructive_primary();
    assert_eq!(keys(&[b("cancel"), delete]), ["delete", "cancel"]);
    // a plain danger command stays away from the primary, and cancel is last
    let reset = ModalButton::new("reset", "Reset").danger();
    assert_eq!(
        keys(&[b("connect").primary(), b("cancel"), reset]),
        ["connect", "reset", "cancel"]
    );
    // the left group first
    let left = ModalButton::new("import", "Import").in_foot_left();
    assert_eq!(
        keys(&[b("cancel"), left, b("ok").primary()]),
        ["import", "ok", "cancel"]
    );
    let _ = ButtonRole::Secondary;
}

fn panel(kind: PanelKind, status: Option<&str>) -> (Modal, PanelKind) {
    let mut modal = Modal::new(
        "Footer",
        vec![
            ModalRow::Text("A line.".into()),
            ModalRow::Buttons {
                buttons: vec![
                    ModalButton::new("ok", "OK").primary(),
                    ModalButton::new("cancel", "Cancel"),
                ],
                selected: 0,
            },
        ],
    );
    modal.footer_status = status.map(str::to_string);
    (modal, kind)
}

fn facts(modal: &Modal, kind: PanelKind) -> DialogFacts<'_> {
    DialogFacts {
        modal,
        icon: emuterra_ui::icons::IconId("help"),
        scroll: 0.0,
        help_visible: true,
        kind,
        title: &modal.title,
    }
}

fn geometry(modal: &Modal, kind: PanelKind) -> (chrome::PanelGeometry, Band, ChromeConfig) {
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let font = face();
    let m = Measurer::new(&font, cfg.font_px);
    let (w, h) = chrome::dialog_content_size(&m, &cfg, &facts(modal, kind));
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
    (geo, client, cfg)
}

#[test]
fn the_footer_is_sixty_four_pixels_and_a_confirmation_seventy_two() {
    for (kind, expected) in [(PanelKind::SmallForm, 64.0), (PanelKind::Confirm, 72.0)] {
        let (modal, kind) = panel(kind, None);
        let (geo, client, _) = geometry(&modal, kind);
        let footer = geo.footer.expect("a panel with buttons has a footer");
        assert!(
            (footer.h - expected).abs() < 0.5,
            "{kind:?}: footer {} px, expected {expected}",
            footer.h
        );
        assert!((footer.w - client.w).abs() < 0.5, "full width");
        assert!(
            (footer.y + footer.h - (client.y + client.h)).abs() < 0.5,
            "the footer ends at the panel's bottom"
        );
        let rule = geo.foot_rule.expect("a rule");
        assert!(
            (rule.y - footer.y).abs() < 0.5,
            "the rule is the footer's top edge"
        );
    }
}

#[test]
fn the_help_toggle_is_hit_in_the_footer_left() {
    let (modal, kind) = panel(PanelKind::SmallForm, None);
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let font = face();
    let m = Measurer::new(&font, cfg.font_px);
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
    let toggle = hits
        .modal_buttons
        .iter()
        .find(|s| s.hit == Hit::ModalHelpToggle)
        .expect("the help toggle is a target in the footer");
    let (geo, _, _) = geometry(&modal, kind);
    let footer = geo.footer.expect("footer");
    assert!(
        toggle.band.y >= footer.y && toggle.band.y + toggle.band.h <= footer.y + footer.h + 0.5,
        "the toggle {:?} is inside the footer {footer:?}",
        toggle.band
    );
    assert!(
        toggle.band.x < footer.x + footer.w * 0.25,
        "at the footer's left"
    );
    // and no button overlaps it
    for spot in &hits.modal_buttons {
        if matches!(spot.hit, Hit::ModalButton(_)) {
            assert!(
                spot.band.x >= toggle.band.x + toggle.band.w - 0.5
                    || spot.band.y >= toggle.band.y + toggle.band.h
                    || spot.band.y + spot.band.h <= toggle.band.y,
                "{:?} overlaps the toggle {:?}",
                spot.band,
                toggle.band
            );
        }
    }
}

#[test]
fn the_status_text_is_painted_in_the_footer_and_cut_with_an_ellipsis() {
    let long =
        "Connecting to a host with a name that is far too long to fit the room the buttons leave";
    let (modal, kind) = panel(PanelKind::SmallForm, Some(long));
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let font = face();
    let m = Measurer::new(&font, cfg.font_px);
    let f = facts(&modal, kind);
    let (w, h) = chrome::dialog_content_size(&m, &cfg, &f);
    let client = Band {
        x: 0.0,
        y: 0.0,
        w,
        h,
    };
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
    let (geo, _, _) = geometry(&modal, kind);
    let footer = geo.footer.expect("footer");
    let status = out
        .labels
        .iter()
        .find(|l| l.text.ends_with('…') && long.starts_with(l.text.trim_end_matches('…')))
        .unwrap_or_else(|| {
            panic!(
                "no cut status text; labels {:?}",
                out.labels.iter().map(|l| &l.text).collect::<Vec<_>>()
            )
        });
    assert!(
        status.y >= footer.y && status.y <= footer.y + footer.h,
        "inside the footer"
    );
    let ok = out
        .labels
        .iter()
        .find(|l| l.text == "OK")
        .expect("OK is painted");
    assert!(
        status.x + chrome::Measurer::new(&font, status.px).width(&status.text) <= ok.x,
        "the status ends before the first button"
    );
    // a short status is drawn whole
    let (modal, kind) = panel(PanelKind::SmallForm, Some("Ready"));
    let f = facts(&modal, kind);
    let mut out = Chrome::plain([0.0; 4], 8.0, 16.0, 200, 100);
    chrome::paint_dialog(
        &m,
        &mut out,
        &cfg,
        client,
        &f,
        &DialogInteraction::default(),
        &mut icons,
    );
    assert!(out.labels.iter().any(|l| l.text == "Ready"));
}

/// Every foot button is 32 px high, at least 96 px wide and 8 px
/// apart.
#[test]
fn every_foot_button_is_32_high_96_wide_and_8_apart() {
    let modal = Modal::new(
        "Footer",
        vec![
            ModalRow::Text("A line.".into()),
            ModalRow::Buttons {
                buttons: vec![
                    ModalButton::new("ok", "OK").primary(),
                    ModalButton::new("delete", "Delete").destructive_primary(),
                    ModalButton::new("cancel", "Cancel"),
                ],
                selected: 2,
            },
        ],
    );
    let kind = PanelKind::SmallForm;
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let font = face();
    let m = Measurer::new(&font, cfg.font_px);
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
    let mut spots: Vec<_> = hits
        .modal_buttons
        .iter()
        .filter_map(|s| match s.hit {
            Hit::ModalButton(_) => Some(s.band),
            _ => None,
        })
        .collect();
    assert_eq!(spots.len(), 3, "three buttons in the foot");
    spots.sort_by(|a, b| a.x.total_cmp(&b.x));
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    assert_eq!(tokens.button_h, 32.0);
    assert_eq!(tokens.button_min_w, 96.0);
    assert_eq!(tokens.button_gap, 8.0);
    for band in &spots {
        assert!(
            (band.h - tokens.button_h).abs() < 0.01,
            "a foot button is {} px high, not 32: {band:?}",
            band.h
        );
        assert!(
            band.w >= tokens.button_min_w - 0.01,
            "a foot button is {} px wide, under 96: {band:?}",
            band.w
        );
    }
    for pair in spots.windows(2) {
        let gap = pair[1].x - (pair[0].x + pair[0].w);
        assert!(
            (gap - tokens.button_gap).abs() < 0.01,
            "the gap between foot buttons is {gap}, not 8: {pair:?}"
        );
    }
    // The far right is the answer that changes nothing: Cancel.
    let rightmost = spots.last().unwrap();
    let cancel = hits
        .modal_buttons
        .iter()
        .find(|s| s.hit == Hit::ModalButton(2))
        .expect("Cancel's hit")
        .band;
    assert!((rightmost.x - cancel.x).abs() < 0.01, "Cancel is last");
}
