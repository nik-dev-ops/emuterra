//! Dialog windows of the wizards, managers and info panels: each panel's layout.
//!
//! One model test per panel (rows, buttons, kind) and one hit dump of the panel in
//! `PanelFrame::Window` at its kind's minimum size: nothing scrolls, nothing is
//! clipped, every target is inside the client. The dump has the shape of
//! `driver_text`'s modal lines (`modal x= y= w= h= name=<key> label=<text>`).

use emuterra_session::Settings;
use emuterra_ui::chrome::{self, Band, ChromeConfig, DialogFacts, Hit, HitMap, Measurer};
use emuterra_ui::modal::{Modal, ModalRow, PanelKind};

fn face() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// The buttons of the panel's foot, in the order they are listed.
fn button_keys(modal: &Modal) -> Vec<String> {
    match modal.rows.last() {
        Some(ModalRow::Buttons { buttons, .. }) => buttons.iter().map(|b| b.key.clone()).collect(),
        _ => Vec::new(),
    }
}

/// The hit dump of `modal` in a dialog window of its kind's minimum size, after the
/// checks: no scroll, every target inside the client.
fn dump_at_min_size(modal: &Modal) -> String {
    let kind = modal.kind();
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let font = face();
    let m = Measurer::new(&font, cfg.font_px);
    let facts = DialogFacts {
        modal,
        icon: emuterra_ui::icons::IconId("help"),
        scroll: 0.0,
        help_visible: true,
        kind,
        title: &modal.title,
    };
    // The minimum is the content's (`dialog_sizes`), not the kind's table.
    let (min_w, min_h) = chrome::dialog_sizes(&m, &cfg, &facts, None).min;
    let client = Band {
        x: 0.0,
        y: 0.0,
        w: min_w,
        h: min_h,
    };
    let l = chrome::dialog_layout(client);
    let geo = chrome::with_dialog_frame(chrome::PanelFrame::Window { client }, kind, || {
        chrome::modal_geometry(&l, &cfg, &m, &modal.title, &modal.rows, 0, None)
    });
    assert_eq!(
        geo.visible,
        modal.rows.len() - usize::from(geo.foot.is_some()),
        "`{}` scrolls at the {kind:?} minimum {min_w}x{min_h}",
        modal.title
    );
    let mut hits = HitMap::blank(0.0, client);
    chrome::hit_dialog(&m, &cfg, &facts, client, &mut hits);
    let mut out = String::new();
    for spot in &hits.modal_buttons {
        let b = spot.band;
        assert!(
            b.x >= -0.5
                && b.y >= -0.5
                && b.x + b.w <= client.w + 0.5
                && b.y + b.h <= client.h + 0.5,
            "`{}`: a target {b:?} is clipped by the {min_w}x{min_h} window",
            modal.title
        );
        if let Hit::ModalButton(n) = spot.hit {
            out.push_str(&format!(
                "modal x={:.1} y={:.1} w={:.1} h={:.1} ordinal={n}\n",
                b.x, b.y, b.w, b.h
            ));
        }
    }
    out
}

// ── remote keys: the folder flow (board 2) ──────────────────────────────────

mod remote_keys_folder {
    use super::*;
    use emuterra_ui::remote_keys_dialog::{self as rk, FolderDialog};

    fn steps(modal: &Modal) -> (Vec<String>, usize) {
        match modal.rows.first() {
            Some(ModalRow::Steps { labels, current }) => (labels.clone(), *current),
            other => panic!("the first row is the Steps row, not {other:?}"),
        }
    }

    #[test]
    fn the_review_step_has_steps_a_table_and_the_three_footer_buttons() {
        let dialog = FolderDialog::for_capture();
        let modal = dialog.modal();
        assert_eq!(modal.kind(), PanelKind::Wizard);
        let (labels, current) = steps(&modal);
        assert_eq!(labels.len(), 3);
        assert_eq!(current, 1, "a previewed plan is the second step");
        assert!(
            modal
                .rows
                .iter()
                .any(|r| matches!(r, ModalRow::List { key, .. } if key == rk::FOLDER_TABLE)),
            "the host table"
        );
        assert!(
            !modal.rows.iter().any(|r| matches!(r, ModalRow::Help(_))),
            "no help line: the hint is an info bar"
        );
        assert!(
            modal
                .rows
                .iter()
                .any(|r| matches!(r, ModalRow::InfoBar { .. })),
            "the findings are an info bar"
        );
        assert_eq!(button_keys(&modal), [rk::RUN, rk::BACK, rk::CLOSE]);
        let ModalRow::Buttons { buttons, .. } = modal.rows.last().unwrap() else {
            unreachable!()
        };
        assert!(
            buttons[0].label.contains('1'),
            "the primary names how many hosts it changes: {}",
            buttons[0].label
        );
        assert!(modal.footer_status.is_some(), "the footer says the counts");
        dump_at_min_size(&modal);
    }

    #[test]
    fn back_returns_to_the_key_step() {
        let mut dialog = FolderDialog::for_capture();
        dialog.back();
        let modal = dialog.modal();
        assert_eq!(steps(&modal).1, 0);
        assert_eq!(button_keys(&modal), [rk::PREVIEW, rk::CLOSE]);
        assert!(
            !modal
                .rows
                .iter()
                .any(|r| matches!(r, ModalRow::List { key, .. } if key == rk::FOLDER_TABLE)),
            "the table is for the review step"
        );
        dump_at_min_size(&modal);
    }

    /// Preview is disabled while no key or fingerprint is chosen,
    /// and the foot's status says what is missing.
    #[test]
    fn the_preview_button_says_why_it_is_off() {
        let mut dialog = FolderDialog::for_capture();
        assert!(dialog.back());
        dialog.sync(&[(rk::FOLDER_OP.to_string(), "remove".to_string())]);
        let modal = dialog.modal();
        let ModalRow::Buttons { buttons, .. } = modal.rows.last().expect("the foot") else {
            panic!("a buttons row")
        };
        let preview = buttons
            .iter()
            .find(|b| b.key == rk::PREVIEW)
            .expect("Preview");
        assert!(!preview.enabled, "nothing is chosen yet");
        assert_eq!(
            modal.footer_status.as_deref(),
            Some("Choose a key or enter the fingerprint to preview."),
            "the footer says why Preview is disabled"
        );
        dump_at_min_size(&modal);
    }
}

// ── remote keys: one host ───────────────────────────────────────────────────

mod remote_keys_host {
    use super::*;
    use emuterra_ui::modal::Tone;
    use emuterra_ui::remote_keys_dialog::{self as rk, HostDialog};

    #[test]
    fn the_key_table_says_its_counts_in_the_footer_and_its_findings_in_bars() {
        let modal = HostDialog::for_capture("list").modal();
        assert_eq!(modal.kind(), PanelKind::Manager);
        assert!(
            modal.footer_status.is_some(),
            "the selection is the footer's status"
        );
        assert_eq!(
            modal.footer_status.as_deref(),
            Some("Select a key to remove it."),
            "nothing is checked yet"
        );
        assert!(
            !modal
                .rows
                .iter()
                .any(|r| matches!(r, ModalRow::Status { .. })),
            "no status row: a message is an info bar, a count is the footer"
        );
        // The table's actions stand in one row under it, the foot holds
        // only Close.
        assert_eq!(button_keys(&modal), [rk::CLOSE]);
        let actions = modal
            .rows
            .iter()
            .position(|r| {
                matches!(r, ModalRow::Buttons { buttons, .. }
                    if buttons.iter().map(|b| b.key.as_str()).eq([rk::ADD, rk::REMOVE]))
            })
            .expect("the actions row");
        assert!(
            matches!(
                modal.rows[actions - 1],
                ModalRow::Choice { .. } | ModalRow::Detail(_)
            ),
            "directly under the table"
        );
        dump_at_min_size(&modal);
    }

    #[test]
    fn a_failed_read_is_an_error_bar_with_retry_as_the_primary() {
        let modal = HostDialog::for_capture("error").modal();
        assert!(matches!(
            modal.rows.first(),
            Some(ModalRow::InfoBar {
                tone: Tone::Error,
                ..
            })
        ));
        assert_eq!(
            button_keys(&modal),
            [rk::COPY_DETAILS, rk::CLOSE, rk::RETRY]
        );
        dump_at_min_size(&modal);
    }

    #[test]
    fn the_add_form_and_the_removal_question_fit_without_scrolling() {
        for which in ["add", "add-advanced", "confirm"] {
            let modal = HostDialog::for_capture(which).modal();
            dump_at_min_size(&modal);
        }
        let confirm = HostDialog::for_capture("confirm").modal();
        assert_eq!(confirm.kind(), PanelKind::Confirm);
        let keys = button_keys(&confirm);
        assert!(
            keys.contains(&rk::CONFIRM_OK.to_string())
                && keys.contains(&rk::CONFIRM_CANCEL.to_string())
        );
    }
}

// ── fixtures the panels below share (fictional names, RFC 5737 addresses) ────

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

// ── folder key ──────────────────────────────────────────────────────────────

mod folder_key {
    use super::*;
    use emuterra_ui::folder_key_dialog as fk;
    use emuterra_ui::modal::Tone;

    #[test]
    fn the_choice_is_a_bar_the_meaning_an_expander_and_the_foot_has_the_primary_first() {
        let modal = fk::modal(
            "/srv/WEB",
            &rotation_source(),
            Some("the choice was cleared"),
        );
        assert_eq!(modal.kind(), PanelKind::Wizard);
        assert!(
            modal.rows.iter().any(|r| matches!(
                r,
                ModalRow::Text(_) | ModalRow::Help(_) | ModalRow::Labelled { .. }
            )),
            "the folder's choice is a state line"
        );
        assert!(
            modal.rows.iter().any(|r| matches!(
                r,
                ModalRow::Expander { key, summary, open: false, .. }
                    if key == "folder-key-details" && !summary.is_empty()
            )),
            "the meaning is a closed expander that already says its answer"
        );
        assert!(
            modal.rows.iter().any(|r| matches!(
                r,
                ModalRow::InfoBar { tone: Tone::Plain, text } if text == "the choice was cleared"
            )),
            "the last button's note is an info bar"
        );
        assert!(
            !modal
                .rows
                .iter()
                .any(|r| matches!(r, ModalRow::Disclosure { .. } | ModalRow::Text(_))),
            "no disclosure and no loose text row"
        );
        assert_eq!(
            button_keys(&modal),
            [fk::CLOSE, fk::GENERATE, fk::CLEAR, fk::USE_FILE]
        );
        dump_at_min_size(&modal);
    }
}

// ── key rotation and install ────────────────────────────────────────────────

mod rotate {
    use super::*;
    use emuterra_core::key_scope::{KeyTarget, Operation};
    use emuterra_core::rotate::{
        FilesState, KeyOrigin, RotationError, RotationErrorKind, RotationReport, ServerState, Step,
    };
    use emuterra_ui::modal::Tone;
    use emuterra_ui::rotate_dialog::{self as rd, HostKeyFacts, RotationEvent, RotationState};

    fn facts(operation: Operation) -> HostKeyFacts {
        HostKeyFacts {
            name: "web-1".into(),
            alias: "web-1".into(),
            identity: (operation == Operation::Rotate)
                .then(|| std::path::PathBuf::from("/home/you/.ssh/id_ed25519")),
            operation,
            folder: Some("WEB".into()),
            default_target: KeyTarget::Own,
            key_type: Default::default(),
        }
    }

    #[test]
    fn the_setup_form_has_an_expander_for_the_steps_and_the_primary_first() {
        for operation in [Operation::Rotate, Operation::Install] {
            let modal = rd::setup_modal(&facts(operation));
            assert_eq!(modal.kind(), PanelKind::Wizard);
            assert!(
                modal
                    .rows
                    .iter()
                    .any(|r| matches!(r, ModalRow::Expander { open: false, .. })),
                "{operation:?}: the steps are a closed expander"
            );
            assert!(
                !modal
                    .rows
                    .iter()
                    .any(|r| matches!(r, ModalRow::Disclosure { .. })),
                "{operation:?}: no disclosure"
            );
            assert_eq!(
                button_keys(&modal).last().map(String::as_str),
                Some(rd::START)
            );
            let ModalRow::Buttons { buttons, .. } = modal.rows.last().unwrap() else {
                unreachable!()
            };
            assert!(
                buttons.iter().find(|b| b.key == rd::START).unwrap().role
                    == emuterra_ui::modal::ButtonRole::Primary
            );
            dump_at_min_size(&modal);
        }
    }

    #[test]
    fn a_failed_run_is_an_error_bar_and_a_finished_one_a_success_bar() {
        let mut failed = RotationState::for_operation("web-1", Operation::Install);
        failed.record(RotationEvent::Finished(Box::new(Err(RotationError {
            step: Step::Append,
            kind: RotationErrorKind::Connect,
            detail: "connection refused".into(),
            server_state: ServerState::Unknown,
            files_state: FilesState::Untouched,
        }))));
        let modal = failed.modal();
        assert_eq!(modal.kind(), PanelKind::Wizard);
        assert!(modal
            .rows
            .iter()
            .any(|r| matches!(r, ModalRow::InfoBar { tone: Tone::Error, text } if text.contains("connection refused"))));
        dump_at_min_size(&modal);

        let mut done = RotationState::new("web-1");
        done.record(RotationEvent::Finished(Box::new(Ok(RotationReport {
            alias: "web-1".into(),
            new_identity: std::path::PathBuf::from("/home/you/.ssh/web-1_ed25519_2026-12-16"),
            public_line: "ssh-ed25519 AAAA".into(),
            fingerprint_sha256: "SHA256:abc".into(),
            retired_identity: Some(std::path::PathBuf::from(
                "/home/you/.ssh/id_ed25519.retired",
            )),
            key_origin: KeyOrigin::Generated,
            old_key_still_used_by: Vec::new(),
            old_key_kept_for: None,
            steps: Vec::new(),
            server_state: ServerState::NewKeyOnly,
            files_state: FilesState::OldKeyRetired,
        }))));
        let modal = done.modal();
        assert!(modal
            .rows
            .iter()
            .any(|r| matches!(r, ModalRow::InfoBar { tone: Tone::Success, text } if text.contains("web-1_ed25519_2026-12-16"))));
        assert!(!modal
            .rows
            .iter()
            .any(|r| matches!(r, ModalRow::Heading(h) if h.is_empty())));
        dump_at_min_size(&modal);
    }
}

// ── key batch (the folder's key checklist) ──────────────────────────────────

mod key_batch {
    use super::*;
    use emuterra_core::key_scope::{FolderMember, FolderStatus, KeyTarget, MemberState, Operation};
    use emuterra_ui::key_batch_dialog::{self as kb, KeyBatch};

    fn status() -> FolderStatus {
        FolderStatus {
            path: "/srv/WEB".to_string(),
            target: KeyTarget::Folder("/srv/WEB".to_string()),
            key: None,
            members: ["web-1", "web-2"]
                .iter()
                .map(|name| FolderMember {
                    name: name.to_string(),
                    alias: name.to_string(),
                    identity: None,
                    state: MemberState::NotDone,
                    operation: Operation::Install,
                })
                .collect(),
        }
    }

    #[test]
    fn the_checklist_says_its_rule_in_a_bar_and_its_progress_in_the_footer() {
        let modal = KeyBatch::from_status(status()).modal();
        assert_eq!(modal.kind(), PanelKind::Wizard);
        assert!(
            modal
                .rows
                .iter()
                .any(|r| matches!(r, ModalRow::InfoBar { .. })),
            "the one-at-a-time rule is an info bar"
        );
        assert!(
            modal
                .footer_status
                .as_deref()
                .is_some_and(|s| s.contains('0') && s.contains('2')),
            "the footer counts the hosts that are done: {:?}",
            modal.footer_status
        );
        assert_eq!(button_keys(&modal), [kb::RUN, kb::CLOSE]);
        dump_at_min_size(&modal);
    }

    /// The hosts are a table (Host, State, Action), one
    /// line each, and there is one Run in the foot - not a Run row per host.
    #[test]
    fn the_hosts_are_a_table_with_one_run() {
        let modal = KeyBatch::from_status(status()).modal();
        let sep = emuterra_ui::modal::CELL_SEPARATOR;
        let header = modal.rows.iter().find_map(|r| match r {
            ModalRow::ColumnHeader(h) => Some(h.clone()),
            _ => None,
        });
        assert_eq!(
            header.as_deref(),
            Some(format!("Host{sep}State{sep}Action").as_str())
        );
        let lines: Vec<&ModalRow> = modal
            .rows
            .iter()
            .filter(|r| matches!(r, ModalRow::Choice { .. }))
            .collect();
        assert_eq!(lines.len(), 2, "one line per host");
        let run_buttons = modal
            .rows
            .iter()
            .filter(|r| matches!(r, ModalRow::Buttons { buttons, .. } if buttons.iter().any(|b| b.key == kb::RUN)))
            .count();
        assert_eq!(run_buttons, 1, "one Run");
    }
}

// ── parallel run ────────────────────────────────────────────────────────────

mod parallel {
    use super::*;
    use emuterra_ui::modal::Tone;
    use emuterra_ui::parallel_dialog::{self as pd, ParallelDialog};

    fn dialog() -> ParallelDialog {
        ParallelDialog::new(
            emuterra_ui::parallel_panel::ParallelForm::from_settings(&Settings::default()),
            emuterra_parallel::Hosts::new(Vec::new(), 8),
        )
    }

    #[test]
    fn the_form_has_a_section_heading_for_the_preview_and_run_as_the_primary() {
        let modal = dialog().modal();
        assert_eq!(modal.kind(), PanelKind::Wizard);
        assert!(
            modal.rows.iter().any(|r| matches!(r, ModalRow::Heading(h) if h == &emuterra_session::tr!(pd::PREVIEW_HEADING))),
            "the preview is a section with a header"
        );
        assert_eq!(button_keys(&modal), [pd::CANCEL, pd::RUN]);
        dump_at_min_size(&modal);
    }

    #[test]
    fn a_run_in_progress_is_an_info_bar_with_cancel_run_alone() {
        let mut d = dialog();
        d.set_running(true);
        let modal = d.results_modal();
        assert_eq!(modal.kind(), PanelKind::Wizard);
        assert!(modal.rows.iter().any(|r| matches!(
            r,
            ModalRow::InfoBar {
                tone: Tone::Warning,
                ..
            }
        )));
        assert!(!modal
            .rows
            .iter()
            .any(|r| matches!(r, ModalRow::Status { .. })));
        assert_eq!(button_keys(&modal), [pd::CANCEL_RUN]);
        dump_at_min_size(&modal);
    }
}

// ── sync two folders ────────────────────────────────────────────────────────

mod sync {
    use super::*;
    use emuterra_transfer::compare::{Direction, SyncPlan};
    use emuterra_transfer::verify::ChecksumAlgo;
    use emuterra_ui::modal::Tone;
    use emuterra_ui::sync_dialog::{self as sd, SyncPanel};

    #[test]
    fn the_uncompared_state_is_a_bar_and_a_plan_gives_the_footer_its_counts() {
        let mut panel = SyncPanel::new("/tmp/left", "/tmp/right", ChecksumAlgo::Blake3, false);
        let modal = panel.modal().clone();
        assert_eq!(modal.kind(), PanelKind::Wizard);
        assert!(modal.rows.iter().any(|r| matches!(
            r,
            ModalRow::InfoBar {
                tone: Tone::Plain,
                ..
            }
        )));
        assert!(!modal.rows.iter().any(|r| matches!(r, ModalRow::Text(_))));
        assert_eq!(modal.footer_status, None, "no plan, no counts");
        assert_eq!(
            button_keys(&modal),
            [sd::COMPARE, sd::RUN, sd::COMPARE_TEXT, sd::CANCEL]
        );
        dump_at_min_size(&modal);

        panel.show_plan(SyncPlan {
            direction: Direction::LeftToRight,
            delete: false,
            copies: Vec::new(),
            removals: Vec::new(),
            conflicts: Vec::new(),
        });
        let modal = panel.modal().clone();
        assert!(!modal
            .rows
            .iter()
            .any(|r| matches!(r, ModalRow::InfoBar { .. })));
        assert!(
            modal.footer_status.is_some(),
            "a plan is counted in the footer"
        );
        dump_at_min_size(&modal);
    }
}

// ── info panels: diff and crash report ──────────────────────────────────────

mod info {
    use super::*;
    use emuterra_ui::modal::Tone;

    #[test]
    fn a_refused_diff_is_a_warning_bar_and_an_equal_pair_a_plain_one() {
        use emuterra_transfer::textdiff::DiffOutcome;
        use emuterra_ui::diff_view::{self as dv, diff_panel};

        let binary = diff_panel("a.bin", "b.bin", &DiffOutcome::Binary);
        assert_eq!(binary.kind(), PanelKind::Info);
        assert!(binary.rows.iter().any(|r| matches!(
            r,
            ModalRow::InfoBar {
                tone: Tone::Warning,
                ..
            }
        )));
        assert!(!binary.rows.iter().any(|r| matches!(r, ModalRow::Text(_))));
        assert_eq!(button_keys(&binary), [dv::CLOSE]);
        dump_at_min_size(&binary);

        let equal = diff_panel("a.txt", "b.txt", &DiffOutcome::Text(Vec::new()));
        assert!(equal.rows.iter().any(|r| matches!(
            r,
            ModalRow::InfoBar {
                tone: Tone::Success,
                ..
            }
        )));
        dump_at_min_size(&equal);
    }

    #[test]
    fn the_crash_report_has_a_warning_bar_over_its_lines_and_fits_the_info_minimum() {
        use emuterra_ui::crash_panel::{self as cp, CrashPanel};

        let panel = CrashPanel {
            path: std::path::PathBuf::from("/nonexistent/crash.txt"),
            text: "emt crash report\nversion: 0.1.0\npanic: boom\n".to_string(),
        };
        let modal = panel.modal();
        assert_eq!(modal.kind(), PanelKind::Info);
        assert!(matches!(
            modal.rows.first(),
            Some(ModalRow::InfoBar {
                tone: Tone::Warning,
                ..
            })
        ));
        assert_eq!(
            CrashPanel::shown_text(&modal),
            "emt crash report\nversion: 0.1.0\npanic: boom"
        );
        assert_eq!(
            button_keys(&modal),
            [cp::COPY, cp::FOLDER, cp::DRAFT, cp::DISMISS]
        );
        dump_at_min_size(&modal);
    }
}

// ── status messages ─────────────────────────────────────────────────────────

mod status_messages {
    use super::*;
    use emuterra_ui::modal::Tone;
    use emuterra_ui::status_details::{self as sd, StatusNote};

    #[test]
    fn the_count_is_the_footer_status_and_an_empty_log_is_a_bar() {
        let notes: Vec<StatusNote> = ["connected to 192.0.2.7", "reloaded the ssh config"]
            .iter()
            .enumerate()
            .map(|(i, t)| StatusNote {
                text: t.to_string(),
                at_ms: i as u64,
            })
            .collect();
        let modal = sd::modal(&notes);
        assert_eq!(modal.kind(), PanelKind::Manager);
        assert!(modal
            .footer_status
            .as_deref()
            .is_some_and(|s| s.contains('2')));
        assert!(!modal.rows.iter().any(|r| matches!(r, ModalRow::Help(_))));
        assert_eq!(button_keys(&modal), [sd::CLOSE, sd::COPY]);
        dump_at_min_size(&modal);

        let empty = sd::modal(&[]);
        assert!(matches!(
            empty.rows.first(),
            Some(ModalRow::InfoBar {
                tone: Tone::Plain,
                ..
            })
        ));
        dump_at_min_size(&empty);
    }
}

// ── host picker ─────────────────────────────────────────────────────────────

mod host_picker {
    use super::*;
    use emuterra_ui::host_picker::{self as hp, HostPicker, PickerHost};

    #[test]
    fn the_picker_counts_the_ticked_hosts_in_the_footer() {
        let mut picker = HostPicker::new(vec![
            PickerHost::new("web-1", "PROD"),
            PickerHost::new("web-2", "PROD"),
            PickerHost::new("db-1", ""),
        ]);
        let before = picker.modal();
        assert_eq!(before.kind(), PanelKind::Manager);
        assert!(
            before
                .footer_status
                .as_deref()
                .is_some_and(|s| s.contains("Tick")),
            "nothing ticked: the status says what to do: {:?}",
            before.footer_status
        );
        assert!(picker.toggle_host("web-1"));
        let after = picker.modal();
        assert!(after
            .footer_status
            .as_deref()
            .is_some_and(|s| s.contains('1') && s.contains('3')));
        assert_eq!(button_keys(&after), [hp::CANCEL, hp::USE]);
        dump_at_min_size(&after);
    }
}

// ── AI agent activity ───────────────────────────────────────────────────────

mod agent_activity {
    use super::*;
    use emuterra_ui::mcp_activity::{self as ma, ActivityLog, Outcome};

    #[test]
    fn the_call_count_is_the_footer_status_and_close_is_the_primary() {
        let empty = ActivityLog::new().modal();
        assert_eq!(empty.kind(), PanelKind::Manager);
        assert_eq!(empty.footer_status, None, "no calls, no counts");
        dump_at_min_size(&empty);

        let now = std::time::Instant::now();
        let mut log = ActivityLog::new();
        for tool in ["run_in_session", "read_output"] {
            log.finished(
                60,
                now,
                tool,
                Some("3"),
                None,
                Outcome::Allowed,
                Some("echo hi"),
                std::time::Duration::from_millis(0),
            );
        }
        let modal = log.modal();
        assert!(modal
            .footer_status
            .as_deref()
            .is_some_and(|s| s.contains('2')));
        assert_eq!(button_keys(&modal), [ma::CLOSE_KEY]);
        dump_at_min_size(&modal);
    }
}

// ── updates and licences ────────────────────────────────────────────────────

mod updates {
    use super::*;
    use emuterra_ui::modal::Tone;
    use emuterra_ui::update_panel::{self as up, UpdateFacts, UpdateState};

    fn facts() -> UpdateFacts {
        UpdateFacts {
            server: Some("https://updates.example.com".to_string()),
            channel: "stable".to_string(),
            automatic: true,
            staged: None,
            available: Some("1.2.3".to_string()),
            test_key: true,
            error: None,
            checked: true,
        }
    }

    #[test]
    fn the_update_status_is_a_bar_and_install_is_the_primary() {
        let modal = UpdateState {
            facts: facts(),
            checking: None,
            confirming: None,
        }
        .modal();
        assert_eq!(modal.kind(), PanelKind::Wizard);
        assert!(
            modal
                .rows
                .iter()
                .filter(|r| matches!(r, ModalRow::InfoBar { .. }))
                .count()
                >= 2,
            "the status and the test-key notice are bars"
        );
        assert!(!modal.rows.iter().any(|r| matches!(r, ModalRow::Text(_))));
        assert_eq!(button_keys(&modal), [up::CLOSE, up::INSTALL]);
        dump_at_min_size(&modal);
    }

    #[test]
    fn the_licences_panel_names_the_file_and_warns_when_it_is_missing() {
        let with = Modal::new(
            "Licenses",
            up::licences_rows(Some("/opt/emuterra/NOTICE"), 3, 1),
        )
        .with_help_kind("pages-show-licences");
        assert_eq!(with.kind(), PanelKind::Info);
        // The path is a fact row, "Notices file | path".
        assert!(with.rows.iter().any(
            |r| matches!(r, ModalRow::Labelled { value, .. } if value.contains("/opt/emuterra/NOTICE"))
        ));
        dump_at_min_size(&with);

        let without = Modal::new("Licenses", up::licences_rows(None, 0, 0))
            .with_help_kind("pages-show-licences");
        assert!(without.rows.iter().any(|r| matches!(
            r,
            ModalRow::InfoBar {
                tone: Tone::Warning,
                ..
            }
        )));
        dump_at_min_size(&without);
    }

    #[test]
    fn the_install_question_fits_its_window() {
        let modal = UpdateState {
            facts: facts(),
            checking: None,
            confirming: Some("1.2.3".to_string()),
        }
        .confirmation()
        .expect("a question");
        assert_eq!(modal.kind(), PanelKind::Confirm);
        assert_eq!(button_keys(&modal), [up::CANCEL, up::CONFIRM]);
        dump_at_min_size(&modal);
    }
}

// ── export ──────────────────────────────────────────────────────────────────

mod export {
    use super::*;
    use emuterra_ui::export_dialog::{self as ed, ExportDialog};
    use emuterra_ui::modal::Tone;

    #[test]
    fn the_warning_and_the_refusal_are_bars_and_export_is_the_primary() {
        let mut d = ExportDialog::new("csv");
        d.with_passwords = true;
        d.path = "/tmp/sessions.csv".to_string();
        d.note = Some("the file could not be written".to_string());
        let modal = d.modal();
        assert_eq!(modal.kind(), PanelKind::Wizard);
        assert!(modal.rows.iter().any(
            |r| matches!(r, ModalRow::InfoBar { tone: Tone::Warning, text } if text.contains("/tmp/sessions.csv"))
        ));
        assert!(modal.rows.iter().any(
            |r| matches!(r, ModalRow::InfoBar { tone: Tone::Error, text } if text.contains("could not be written"))
        ));
        assert!(!modal
            .rows
            .iter()
            .any(|r| matches!(r, ModalRow::Status { .. })));
        assert_eq!(button_keys(&modal), [ed::CANCEL, ed::EXPORT]);
        dump_at_min_size(&modal);
    }
}

// ── import checklist ────────────────────────────────────────────────────────

mod import {
    use super::*;
    use emuterra_session::import::Candidate;
    use emuterra_session::importers::{ImportSource, Imported, Skipped};
    use emuterra_ui::import_dialog::{self as id, ImportDialog};
    use emuterra_ui::modal::{ButtonRole, Tone};

    fn imported() -> Imported {
        Imported {
            source: ImportSource::Rdm,
            candidates: vec![Candidate {
                alias: "web-1".to_string(),
                file: std::path::PathBuf::from("/tmp/hosts.rdm"),
                line: 0,
                group: Some("PROD".to_string()),
                user: "root".to_string(),
                hostname: "192.0.2.10".to_string(),
                port: 2222,
                imported: false,
                identity_file: None,
                note: String::new(),
            }],
            skipped: vec![Skipped {
                name: "desktop-1".to_string(),
                reason: "not an SSH session".to_string(),
            }],
        }
    }

    #[test]
    fn the_skipped_sessions_are_a_warning_bar_and_the_footer_counts_the_ticks() {
        let mut dialog = ImportDialog::from_imported(&imported());
        let modal = dialog.modal();
        assert_eq!(modal.kind(), PanelKind::Wizard);
        assert!(modal.rows.iter().any(
            |r| matches!(r, ModalRow::InfoBar { tone: Tone::Warning, text } if text.contains("desktop-1"))
        ));
        assert!(!modal.rows.iter().any(|r| matches!(r, ModalRow::Text(_))));
        assert!(
            modal
                .footer_status
                .as_deref()
                .is_some_and(|s| s.contains("Tick the hosts")),
            "Import is disabled and the status says why: {:?}",
            modal.footer_status
        );
        let Some(ModalRow::Buttons { buttons, .. }) = modal.rows.last() else {
            panic!("the foot");
        };
        let import = buttons
            .iter()
            .find(|b| b.key.ends_with(id::IMPORT))
            .expect("the Import button");
        assert_eq!(import.role, ButtonRole::Primary);
        dump_at_min_size(&modal);
    }
}

// ── shell integration ───────────────────────────────────────────────────────

mod shell_integration {
    use super::*;
    use emuterra_ui::modal::Tone;
    use emuterra_ui::shell_integration_dialog::{
        self as si, ShellIntegrationEnv, ShellIntegrationPanel,
    };

    #[test]
    fn the_notices_are_bars_and_install_is_the_primary_with_close_last() {
        let home = tempfile::tempdir().expect("a temporary home");
        let dialog = ShellIntegrationPanel::new(ShellIntegrationEnv {
            home: home.path().to_path_buf(),
            settings_path: None,
        });
        let modal = dialog.modal();
        assert_eq!(modal.kind(), PanelKind::Wizard);
        assert!(!modal.rows.iter().any(|r| matches!(r, ModalRow::Text(_))));
        assert!(
            modal
                .rows
                .iter()
                .filter(|r| matches!(r, ModalRow::InfoBar { .. } | ModalRow::Heading(_)))
                .count()
                >= 2,
            "the change line and the snippet's safety line"
        );
        assert!(modal.rows.iter().any(|r| matches!(
            r,
            ModalRow::InfoBar {
                tone: Tone::Plain | Tone::Warning,
                ..
            }
        )));
        let keys = button_keys(&modal);
        assert!(
            keys.contains(&si::INSTALL.to_string())
                && keys.last().map(String::as_str) != Some(si::INSTALL)
        );
        dump_at_min_size(&modal);
    }
}
