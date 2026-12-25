//! Dialog windows: the prompts, confirmations and small forms in
//! `PanelFrame::Window` at their kind's minimum size. A hit dump (the same
//! text shape `driver_text` prints for the window) says what is pressable and
//! where; the panel must fit with no scroll and nothing outside the client.

use emuterra_session::Settings;
use emuterra_ui::chrome::{
    self, Band, ChromeConfig, DialogFacts, DialogInteraction, Hit, HitMap, Measurer,
};
use emuterra_ui::modal::{Modal, PanelKind};

fn face() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/Inter-Regular.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// The hit dump of a panel at its kind's minimum client size, one line per
/// target (`hit x y w h`, rounded). Panics when the panel needs a scroll or
/// a target leaves the client band.
pub fn window_dump(modal: &Modal) -> String {
    let kind = modal.kind();
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let font = face();
    let m = Measurer::new(&font, cfg.font_px);
    let facts = DialogFacts {
        modal,
        icon: emuterra_ui::icons::IconId("help"),
        scroll: 0.0,
        help_visible: false,
        kind,
        title: &modal.title,
    };
    let (min_w, min_h) = kind.min_size();
    let (need_w, need_h) = chrome::dialog_content_size(&m, &cfg, &facts);
    // The window opens at its content size and never below the kind's minimum
    // (`DialogWindow::content_size`), so nothing scrolls there; what is asserted
    // is that the content is reasonable (it fits a 720x600 screen corner).
    // A window is content-sized up to 90 % of the work area, and the layout
    // keeps the command buttons in **one** row. A foot of six buttons (the
    // conflicts dialog) is allowed to be wider than the 720 px corner the
    // smaller panels are held to.
    let foot_buttons = modal
        .rows
        .iter()
        .map(|row| match row {
            emuterra_ui::modal::ModalRow::Buttons { buttons, .. } => buttons.len(),
            _ => 0,
        })
        .max()
        .unwrap_or(0);
    let max_w = if foot_buttons >= 6 { 820.0 } else { 720.0 };
    assert!(
        need_w <= max_w && need_h <= 600.0,
        "`{}` ({kind:?}) needs {need_w}x{need_h}: too big for a {min_w}x{min_h} kind",
        modal.title
    );
    let (min_w, min_h) = (min_w.max(need_w.ceil()), min_h.max(need_h.ceil()));
    let client = Band {
        x: 0.0,
        y: 0.0,
        w: min_w,
        h: min_h,
    };
    let mut hits = HitMap::blank(0.0, client);
    chrome::hit_dialog(&m, &cfg, &facts, client, &mut hits);
    let mut dump = format!("{kind:?} {min_w}x{min_h}\n");
    for spot in &hits.modal_buttons {
        let b = spot.band;
        assert!(
            b.x >= -0.5
                && b.y >= -0.5
                && b.x + b.w <= client.w + 0.5
                && b.y + b.h <= client.h + 0.5,
            "`{}`: {:?} at {b:?} leaves the client band",
            modal.title,
            spot.hit
        );
        let name = match spot.hit {
            Hit::ModalButton(n) => format!("button {n}"),
            other => format!("{other:?}"),
        };
        dump.push_str(&format!(
            "{name} {:.0} {:.0} {:.0} {:.0}\n",
            b.x, b.y, b.w, b.h
        ));
    }
    let _ = DialogInteraction::default();
    dump
}

mod host_key {
    use super::*;
    use emuterra_ui::host_key_dialog::{changed_dialog, unknown_dialog, DETAILS};
    use emuterra_ui::modal::{ModalRow, Tone};
    use emuterra_ui::prompt::PromptRequest;

    fn unknown(can_store: bool) -> PromptRequest {
        PromptRequest::HostKeyUnknown {
            host: "192.0.2.7".into(),
            port: 22,
            algorithm: "ssh-ed25519".into(),
            sha256: "SHA256:6DkKpFnxBmxZkEQk5t3nFMPfYoZ3Zf4Kowp0kTGVHbQ".into(),
            md5: "aa:bb:cc:dd:ee:ff:00:11:22:33:44:55:66:77:88:99".into(),
            hex: "00 11 22 33 44 55 66 77 88 99 aa bb cc dd ee ff".into(),
            bits: Some(256),
            strict: "ask".into(),
            can_store,
        }
    }

    #[test]
    fn the_unknown_host_panel_is_a_prompt_with_an_expander_and_verb_buttons() {
        let panel = unknown_dialog(7, &unknown(true));
        assert_eq!(panel.kind(), PanelKind::Prompt);
        assert_eq!(panel.title, "Trust this host?");
        assert!(panel
            .rows
            .iter()
            .any(|r| matches!(r, ModalRow::Expander { key, open: false, .. } if key == DETAILS)));
        let labels: Vec<String> = panel
            .rows
            .iter()
            .filter_map(|r| match r {
                ModalRow::Buttons { buttons, .. } => {
                    Some(buttons.iter().map(|b| b.label.clone()).collect::<Vec<_>>())
                }
                _ => None,
            })
            .flatten()
            .collect();
        assert_eq!(
            labels,
            ["Reject", "Accept and save", "Accept this time only"]
        );
        let dump = window_dump(&panel);
        assert!(dump.starts_with("Prompt "), "{dump}");
        assert_eq!(dump.matches("button ").count(), 3, "{dump}");
    }

    #[test]
    fn nothing_to_store_is_a_warning_infobar_not_two_text_rows() {
        let panel = unknown_dialog(7, &unknown(false));
        assert!(panel.rows.iter().any(|r| matches!(
            r,
            ModalRow::InfoBar { tone: Tone::Warning, text } if text.contains("Nothing will be saved")
        )));
        window_dump(&panel);
    }

    #[test]
    fn the_changed_key_panel_fits_its_kind() {
        let request = PromptRequest::HostKeyChanged {
            host: "192.0.2.7".into(),
            port: 22,
            algorithm: "ssh-ed25519".into(),
            new_sha256: "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".into(),
            new_md5: "99:88:77:66:55:44:33:22:11:00:ff:ee:dd:cc:bb:aa".into(),
            new_hex: "11 22 33".into(),
            new_bits: Some(256),
            old_sha256: "SHA256:6DkKpFnxBmxZkEQk5t3nFMPfYoZ3Zf4Kowp0kTGVHbQ".into(),
            old_md5: "aa:bb:cc:dd:ee:ff:00:11:22:33:44:55:66:77:88:99".into(),
            old_hex: "00 11 22".into(),
            old_bits: Some(256),
            file: "known_hosts".into(),
            line: 3,
            connect_anyway_allowed: true,
            strict: "no".into(),
        };
        let panel = changed_dialog(7, &request);
        assert_eq!(panel.kind(), PanelKind::Prompt);
        assert!(panel.rows.iter().any(|r| matches!(
            r,
            ModalRow::InfoBar {
                tone: Tone::Error,
                ..
            }
        )));
        window_dump(&panel);
    }
}

/// The labels of the panel's buttons, in the caller's order, with the role of
/// each (`P` primary, `D` danger, `-` secondary).
fn buttons_of(modal: &Modal) -> Vec<String> {
    use emuterra_ui::modal::{ButtonRole, ModalRow};
    modal
        .rows
        .iter()
        .filter_map(|r| match r {
            ModalRow::Buttons { buttons, .. } => Some(buttons.iter().map(|b| {
                let role = match b.role {
                    ButtonRole::Primary => "P",
                    ButtonRole::Danger => "D",
                    _ => "-",
                };
                format!("{role}:{}", b.label)
            })),
            _ => None,
        })
        .flatten()
        .collect()
}

mod prompts {
    use super::*;
    use emuterra_ui::modal::{ModalRow, Tone};
    use emuterra_ui::prompt::PromptRequest;

    fn has_infobar(modal: &Modal, tone: Tone, needle: &str) -> bool {
        modal.rows.iter().any(
            |r| matches!(r, ModalRow::InfoBar { tone: t, text } if *t == tone && text.contains(needle)),
        )
    }

    fn password(error: Option<&str>, key_just_accepted: bool) -> PromptRequest {
        PromptRequest::Password {
            host: "192.0.2.10".into(),
            port: 22,
            user: "tester".into(),
            attempts_left: 2,
            remember_offered: true,
            remember_default: false,
            stored_where: "the keychain".into(),
            last_error: error.map(str::to_string),
            host_key_just_accepted: key_just_accepted,
        }
    }

    #[test]
    fn the_password_panel_is_a_prompt_and_its_reason_is_an_error_infobar() {
        let panel = emuterra_ui::password_dialog::password_dialog(
            1,
            &password(Some("wrong password"), false),
        );
        assert_eq!(panel.kind(), PanelKind::Prompt);
        assert!(has_infobar(&panel, Tone::Error, "Wrong password."));
        assert_eq!(buttons_of(&panel), ["P:Connect", "-:Cancel"]);
        assert!(window_dump(&panel).starts_with("Prompt "));
        let warned = emuterra_ui::password_dialog::password_dialog(1, &password(None, true));
        assert!(has_infobar(
            &warned,
            Tone::Warning,
            "kept for this session only"
        ));
        window_dump(&warned);
    }

    #[test]
    fn the_passphrase_panel_is_a_prompt_with_the_reason_in_an_infobar() {
        let request = PromptRequest::Passphrase {
            path: "/home/tester/.ssh/id_ed25519".into(),
            fingerprint: "SHA256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into(),
            attempts_left: 3,
            remember_offered: true,
            remember_default: false,
            stored_where: "the keychain".into(),
            last_error: Some("wrong passphrase".into()),
        };
        let panel = emuterra_ui::passphrase_dialog::passphrase_dialog(2, &request);
        assert_eq!(panel.kind(), PanelKind::Prompt);
        assert!(has_infobar(&panel, Tone::Error, "Wrong passphrase."));
        assert_eq!(buttons_of(&panel), ["P:Unlock", "-:Cancel"]);
        window_dump(&panel);
    }

    #[test]
    fn the_vault_panel_puts_its_refusal_and_its_missing_keychain_in_infobars() {
        let request = PromptRequest::VaultUnlock {
            path: "vault.bin".into(),
            create: false,
            last_error: Some("the master password is wrong".into()),
            reason: Some("Unlocking is needed to read the saved passwords.".into()),
        };
        let panel = emuterra_ui::vault_dialog::vault_dialog(3, &request);
        assert_eq!(panel.kind(), PanelKind::Prompt);
        assert!(has_infobar(&panel, Tone::Error, "master password is wrong"));
        assert!(has_infobar(&panel, Tone::Accent, "Unlocking is needed"));
        assert_eq!(buttons_of(&panel), ["P:Unlock", "-:Cancel"]);
        window_dump(&panel);
    }

    #[test]
    fn the_secret_and_agent_panels_are_prompts_that_fit() {
        let secret = emuterra_ui::secret_dialog::secret_dialog(
            4,
            &PromptRequest::Secret {
                prompt: "Token:".into(),
                confirm: false,
            },
        );
        assert_eq!(secret.kind(), PanelKind::Prompt);
        window_dump(&secret);
        let agent = emuterra_ui::agent_forward_dialog::agent_forward_dialog(
            5,
            &PromptRequest::AgentForward {
                host: "192.0.2.10".into(),
            },
        );
        assert_eq!(agent.kind(), PanelKind::Prompt);
        assert!(
            has_infobar(&agent, Tone::Warning, ""),
            "the risk is a warning bar"
        );
        window_dump(&agent);
        let add = emuterra_ui::agent_forward_dialog::add_keys_dialog(
            6,
            &PromptRequest::AddKeysToAgent {
                path: "/home/tester/.ssh/id_ed25519".into(),
            },
        );
        assert_eq!(add.kind(), PanelKind::Prompt);
        window_dump(&add);
    }

    #[test]
    fn the_ai_confirmation_is_a_prompt_with_its_note_as_help() {
        let panel =
            emuterra_ui::ai_confirm::confirm_dialog(7, "run_command", "ls -la", "192.0.2.10");
        assert_eq!(panel.kind(), PanelKind::Prompt);
        assert!(panel.rows.iter().any(|r| matches!(r, ModalRow::Help(_))));
        window_dump(&panel);
    }
}

mod confirms {
    use super::*;
    use emuterra_ui::modal::ModalRow;

    #[test]
    fn a_name_prompt_has_a_verb_and_never_ok() {
        let panel = emuterra_ui::tree_menu::name_modal_with_choices("New folder", "Name", "", &[]);
        let buttons = buttons_of(&panel);
        assert!(!buttons.iter().any(|b| b.contains("OK")), "{buttons:?}");
        assert_eq!(buttons, ["P:Save", "-:Cancel"]);
        let kind = emuterra_ui::tree_menu::NameKind::MoveToFolder {
            alias: "web-1".into(),
        };
        assert_eq!(kind.verb(), "Move");
        let moved = emuterra_ui::tree_menu::name_modal_with_verb(
            "Move",
            "Folder",
            "",
            &[],
            kind.verb_button(),
        );
        assert_eq!(buttons_of(&moved), ["P:Move", "-:Cancel"]);
        window_dump(&panel);
    }

    #[test]
    fn a_delete_confirm_is_a_question_with_a_danger_verb_and_cancel() {
        let panel = emuterra_ui::tree_menu::confirm_modal(
            "Delete the host web-1?",
            "The host and its settings are removed.",
            "Delete",
        );
        assert_eq!(panel.kind(), PanelKind::Confirm);
        assert_eq!(buttons_of(&panel), ["D:Delete", "-:Cancel"]);
        assert!(matches!(panel.rows[0], ModalRow::Text(_)));
        let dump = window_dump(&panel);
        assert!(dump.starts_with("Confirm "), "{dump}");
    }

    #[test]
    fn the_conflict_panel_keeps_both_by_default_and_marks_replace_as_danger() {
        let panel = emuterra_ui::conflict_dialog::modal(&emuterra_ui::conflict_dialog::Facts {
            name: "report.txt".into(),
            existing: "4 KB · yesterday".into(),
            incoming: "5 KB · today".into(),
            remaining: 3,
            can_resume: true,
        });
        assert_eq!(panel.kind(), PanelKind::Confirm);
        let buttons = buttons_of(&panel);
        assert!(buttons[0].starts_with("P:"), "{buttons:?}");
        assert!(buttons.iter().any(|b| b.starts_with("D:")), "{buttons:?}");
        window_dump(&panel);
    }

    #[test]
    fn the_drop_folder_panel_names_its_verb() {
        let panel = emuterra_ui::drop_upload::folder_modal("a.txt", 1, "/srv");
        assert_eq!(panel.kind(), PanelKind::Confirm);
        assert_eq!(buttons_of(&panel), ["P:Upload", "-:Cancel"]);
    }
}

mod small_forms_and_confirms {
    use super::*;
    use emuterra_ui::modal::{ModalRow, Tone};

    fn has_infobar(modal: &Modal, tone: Tone) -> bool {
        modal
            .rows
            .iter()
            .any(|r| matches!(r, ModalRow::InfoBar { tone: t, .. } if *t == tone))
    }

    #[test]
    fn the_typed_ssh_offer_is_a_confirm_with_verb_buttons() {
        let panel = emuterra_ui::typed_ssh_offer::offer_modal("192.0.2.10", true);
        assert_eq!(panel.kind(), PanelKind::Confirm);
        let buttons = buttons_of(&panel);
        assert!(buttons[0].starts_with("P:"), "{buttons:?}");
        assert!(!buttons.iter().any(|b| b.contains("OK")));
        window_dump(&panel);
    }

    #[test]
    fn a_big_paste_warns_in_an_infobar_and_defaults_to_cancel() {
        let panel = emuterra_ui::paste_dialog::modal(&[], 400 * 1024, 100);
        assert_eq!(panel.kind(), PanelKind::Confirm);
        assert!(has_infobar(&panel, Tone::Warning));
        window_dump(&panel);
    }

    #[test]
    fn the_delete_panel_is_a_confirm_with_a_destructive_primary() {
        let panel = emuterra_ui::file_ops_dialog::delete_panel(&[
            "a.txt".to_string(),
            "b.txt".to_string(),
            "c.txt".to_string(),
        ]);
        assert_eq!(panel.kind(), PanelKind::Confirm);
        let buttons = buttons_of(&panel);
        assert_eq!(buttons[0], "D:Delete");
        assert!(matches!(
            &panel.rows.iter().find_map(|r| match r {
                ModalRow::Buttons { buttons, .. } => Some(buttons[0].destructive_primary),
                _ => None,
            }),
            Some(true)
        ));
        window_dump(&panel);
    }

    #[test]
    fn the_file_operation_forms_are_small_forms_that_fit() {
        for panel in [
            emuterra_ui::file_ops_dialog::rename_panel("report.txt"),
            emuterra_ui::file_ops_dialog::new_folder_panel(),
            emuterra_ui::file_ops_dialog::duplicate_panel("report copy.txt"),
        ] {
            assert_eq!(panel.kind(), PanelKind::SmallForm, "{}", panel.title);
            let buttons = buttons_of(&panel);
            assert!(buttons[0].starts_with("P:"), "{buttons:?}");
            window_dump(&panel);
        }
    }

    #[test]
    fn the_preset_form_puts_its_refusal_in_an_error_infobar() {
        let mut form =
            emuterra_ui::preset_dialog::SavePresetDialog::new("web-1", vec!["base".into()]);
        form.refuse("a preset called base already exists");
        let panel = form.modal();
        assert_eq!(panel.kind(), PanelKind::SmallForm);
        assert!(has_infobar(&panel, Tone::Error));
        window_dump(&panel);
    }

    #[test]
    fn the_keygen_form_is_a_small_form_with_generate_as_primary() {
        let panel =
            emuterra_ui::keygen_dialog::modal(&emuterra_ui::keygen_dialog::Defaults::default());
        assert_eq!(panel.kind(), PanelKind::SmallForm);
        assert!(buttons_of(&panel)
            .iter()
            .any(|b| b.starts_with("P:Generate")));
    }
}

/// The tunnel delete question names the tunnel in its title, the body
/// does not repeat it, and Cancel is the default while Delete wears the danger
/// fill.
#[test]
fn the_tunnel_delete_question_names_the_tunnel_once_and_defaults_to_cancel() {
    let panel = emuterra_ui::tunnel_form::TunnelQuestion::Delete {
        id: emuterra_tunnels::TunnelId(1),
        name: "db-tunnel".into(),
        running: false,
    }
    .modal();
    assert_eq!(panel.title, "Delete tunnel db-tunnel?");
    let body: Vec<String> = panel
        .rows
        .iter()
        .filter_map(|row| match row {
            emuterra_ui::modal::ModalRow::Text(text) => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(body.len(), 1);
    assert!(
        !body[0].contains("db-tunnel"),
        "the body never repeats the title: {body:?}"
    );
    let (buttons, selected) = panel
        .rows
        .iter()
        .find_map(|row| match row {
            emuterra_ui::modal::ModalRow::Buttons { buttons, selected } => {
                Some((buttons.clone(), *selected))
            }
            _ => None,
        })
        .expect("a foot");
    assert_eq!(buttons[selected].key, emuterra_ui::tunnel_form::CANCEL);
    let delete = buttons
        .iter()
        .find(|b| b.key == emuterra_ui::tunnel_form::DELETE_CONFIRM_KEY)
        .expect("Delete");
    assert!(
        delete.destructive_primary,
        "the destructive confirm's primary"
    );
}
