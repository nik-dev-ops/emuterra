//! The host key questions put the answer that changes nothing at the far
//! right, the warning first, and the fingerprints as whole monospace lines.

use emuterra_ui::host_key_dialog::{changed_dialog, unknown_dialog};
use emuterra_ui::modal::{button_paint_order, Modal, ModalRow, Tone};
use emuterra_ui::prompt::PromptRequest;
use emuterra_ui::prompt::CANCEL;

fn changed() -> PromptRequest {
    PromptRequest::HostKeyChanged {
        host: "192.0.2.10".into(),
        port: 2222,
        algorithm: "ssh-ed25519".into(),
        new_sha256: "SHA256:z0YqUXu08RdobYgHdq+egXgFL3RDQi7lJCT/B+YUqrg".into(),
        new_md5: "6d:92:69:10:29:e0:c8:17:96:30:47:5e:ca:1f:5f:3e".into(),
        new_hex: "11 22 33".into(),
        new_bits: Some(256),
        old_sha256: "SHA256:T3xBrJ5oAmJuYicmG+i+nb2bm7zj0k2G+rIBqqj54lo".into(),
        old_md5: "aa:bb:cc:dd:ee:ff:00:11:22:33:44:55:66:77:88:99".into(),
        old_hex: "00 11 22".into(),
        old_bits: Some(256),
        file: "known_hosts".into(),
        line: 12,
        connect_anyway_allowed: true,
        strict: "no".into(),
    }
}

fn unknown(can_store: bool) -> PromptRequest {
    PromptRequest::HostKeyUnknown {
        host: "192.0.2.7".into(),
        port: 22,
        algorithm: "ssh-ed25519".into(),
        sha256: "SHA256:z0YqUXu08RdobYgHdq+egXgFL3RDQi7lJCT/B+YUqrg".into(),
        md5: "aa:bb".into(),
        hex: "11 22".into(),
        bits: Some(256),
        strict: "ask".into(),
        can_store,
    }
}

fn foot_keys_in_paint_order(modal: &Modal) -> Vec<String> {
    let Some(ModalRow::Buttons { buttons, .. }) = modal.rows.last() else {
        panic!("a foot")
    };
    button_paint_order(buttons)
        .into_iter()
        .map(|i| buttons[i].key.clone())
        .collect()
}

#[test]
fn reject_stands_last_and_is_the_default_in_every_host_key_question() {
    for modal in [
        changed_dialog(2, &changed()),
        unknown_dialog(2, &unknown(true)),
        unknown_dialog(2, &unknown(false)),
    ] {
        let keys = foot_keys_in_paint_order(&modal);
        assert_eq!(keys.last().map(String::as_str), Some(CANCEL), "{keys:?}");
        let Some(ModalRow::Buttons { buttons, selected }) = modal.rows.last() else {
            unreachable!()
        };
        assert_eq!(
            buttons[*selected].key, CANCEL,
            "Reject is the Enter default"
        );
    }
    let keys = foot_keys_in_paint_order(&changed_dialog(2, &changed()));
    assert_eq!(keys.len(), 3);
    assert_eq!(
        keys[0], "replace",
        "Replace the key comes before Connect anyway"
    );
}

#[test]
fn the_warning_comes_first_then_the_instruction_then_whole_fingerprints() {
    let modal = changed_dialog(2, &changed());
    let bar = modal
        .rows
        .iter()
        .position(|r| {
            matches!(
                r,
                ModalRow::InfoBar {
                    tone: Tone::Error,
                    ..
                }
            )
        })
        .expect("the warning bar");
    let first_code = modal
        .rows
        .iter()
        .position(|r| matches!(r, ModalRow::Code(_)))
        .expect("a fingerprint row");
    assert!(bar < first_code);
    let codes: Vec<&String> = modal
        .rows
        .iter()
        .filter_map(|r| match r {
            ModalRow::Code(t) => Some(t),
            _ => None,
        })
        .collect();
    assert_eq!(codes.len(), 2, "the saved and the new fingerprint");
    assert!(codes
        .iter()
        .all(|c| c.starts_with("SHA256:") && c.len() > 40));
}

// -- actions stand at the list, the foot holds the way out ----

fn button_row_keys(modal: &Modal, index: usize) -> Vec<String> {
    match &modal.rows[index] {
        ModalRow::Buttons { buttons, .. } => buttons.iter().map(|b| b.key.clone()).collect(),
        other => panic!("not a buttons row: {other:?}"),
    }
}

#[test]
fn the_import_checklists_helper_stands_above_the_list_and_import_says_why_it_is_off() {
    use emuterra_ui::import_dialog::ImportDialog;
    let candidates: Vec<emuterra_session::import::Candidate> = ["web-1", "db-1"]
        .iter()
        .map(|a| emuterra_session::import::Candidate {
            alias: (*a).into(),
            file: "config".into(),
            line: 3,
            group: Some("PROD".into()),
            user: "deploy".into(),
            hostname: "192.0.2.10".into(),
            port: 22,
            imported: false,
            identity_file: None,
            note: String::new(),
        })
        .collect();
    let modal = ImportDialog::new(&candidates).modal();
    let header = modal
        .rows
        .iter()
        .position(|r| matches!(r, ModalRow::ColumnHeader(_)))
        .expect("the table");
    assert!(button_row_keys(&modal, header - 1)
        .iter()
        .any(|k| k.ends_with("select_group")));
    let foot = foot_keys_in_paint_order(&modal);
    assert!(
        !foot.iter().any(|k| k.ends_with("select_group")),
        "no list helper in the foot: {foot:?}"
    );
    assert!(
        foot.last().is_some_and(|k| k.ends_with("close")),
        "{foot:?}"
    );
    assert_eq!(
        modal.footer_status.as_deref(),
        Some("Tick the hosts to import.")
    );
}

/// B8 (second design pass): the changed-host-key window is sized to its
/// content — no empty band between the last body row and the foot.
#[test]
fn the_changed_host_key_window_has_no_empty_band_above_its_foot() {
    use emuterra_session::Settings;
    use emuterra_ui::chrome::{self, Band, ChromeConfig, DialogFacts, Measurer, PanelFrame};
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/Inter-Regular.ttf"
    ))
    .expect("the bundled font");
    let font = emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads");
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let m = Measurer::new(&font, cfg.font_px);
    let modal = changed_dialog(2, &changed());
    let facts = DialogFacts {
        modal: &modal,
        icon: emuterra_ui::icons::IconId("help"),
        scroll: 0.0,
        help_visible: true,
        kind: modal.kind(),
        title: &modal.title,
    };
    let natural = chrome::dialog_sizes(&m, &cfg, &facts, None).natural;
    let client = Band {
        x: 0.0,
        y: 0.0,
        w: natural.0,
        h: natural.1,
    };
    let l = chrome::dialog_layout(client);
    let geo = chrome::with_dialog_frame(PanelFrame::Window { client }, modal.kind(), || {
        chrome::modal_geometry(&l, &cfg, &m, &modal.title, &modal.rows, 0, None)
    });
    let pin = modal
        .rows
        .iter()
        .position(|r| matches!(r, ModalRow::Pin))
        .expect("pin");
    let last_body = chrome::modal_row_band(&geo, &cfg, &m, pin - 1).expect("last body row");
    let footer = geo.footer.expect("the footer band");
    let gap = footer.y - (last_body.y + last_body.h);
    assert!(
        gap <= 32.0 * cfg.scale,
        "the band above the foot is {gap} px (last body bottom {}, footer top {})",
        last_body.y + last_body.h,
        footer.y
    );
}
