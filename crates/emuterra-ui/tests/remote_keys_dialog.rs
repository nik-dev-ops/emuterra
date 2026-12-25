//! The native **server keys** dialog: the panel is built from the view model,
//! the destructive button is the danger button with **Cancel** focused, the
//! add form validates live and the catalogue has every sentence in both
//! languages.

use std::sync::Arc;

use emuterra_core::remote_keys::parse::KeyFlag;
use emuterra_core::remote_keys::service::{
    AccountEntry, AccountSnapshot, EditResult, FileSnapshot, InputFactory, KeyRow, Limits,
    LocalKeyInfo, Snapshot,
};
use emuterra_core::remote_keys::{ErrorKind, RemoteKeysError, ServerFileState, Step};
use emuterra_ui::modal::{ButtonRole, Modal, ModalPurpose, ModalRow};
use emuterra_ui::remote_keys_dialog::{
    FolderDialog, HostDialog, HostEvent, HostView, ADD, ADD_ACCOUNT, ADD_OK, ADD_PASTE, ADD_SOURCE,
    CLOSE, CONFIRM_CANCEL, CONFIRM_OK, FOLDER_ACCOUNT, FOLDER_ACCOUNT_NAME, FOLDER_FINGERPRINT,
    FOLDER_OP, OTHER_WAY, PREVIEW, REMOVE, RETRY, ROW_PREFIX,
};

const FP_A: &str = "SHA256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const FP_B: &str = "SHA256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const ED: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl laptop@example";

fn key(fp: &str, ty: &str, bits: Option<u32>, comment: &str) -> KeyRow {
    KeyRow {
        fingerprint: fp.into(),
        key_type: ty.into(),
        bits,
        comment: comment.into(),
        options: String::new(),
        line: format!("{ty} AAAA {comment}"),
        cert_authority: false,
        flags: Vec::new(),
        local_name: None,
        session_key: false,
    }
}

fn snapshot(keys: Vec<KeyRow>, connected: &str, account: &str) -> Snapshot {
    Snapshot {
        host: "web-01".into(),
        connected_as: connected.into(),
        is_root: connected == "root",
        accounts: vec![
            AccountEntry {
                name: "deploy".into(),
                editable: true,
                keys: Some(2),
            },
            AccountEntry {
                name: "root".into(),
                editable: true,
                keys: None,
            },
        ],
        hidden: 0,
        session_key_exact: true,
        current: AccountSnapshot {
            name: account.into(),
            editable: true,
            managed_by: None,
            target: Some(FileSnapshot {
                path: "/home/deploy/.ssh/authorized_keys".into(),
                sha256: Some("abc".into()),
                keys,
                unparsed: Vec::new(),
                permission_paths: Vec::new(),
                error: None,
            }),
            other_keys: 0,
        },
    }
}

fn dialog() -> HostDialog {
    // The worker's connection always fails: the tests feed the events.
    let factory: Arc<InputFactory> = Arc::new(|_alias: &str| {
        Err(RemoteKeysError::new(
            Step::Connect,
            ErrorKind::Connect,
            "no network in a test",
            ServerFileState::Unchanged,
        ))
    });
    HostDialog::open(
        "web-01",
        "web-01",
        factory,
        Limits {
            max_accounts: 10,
            backups: 2,
            parallel: 1,
        },
    )
}

fn loaded(d: &mut HostDialog, snap: Snapshot) {
    d.record(HostEvent::Local(vec![LocalKeyInfo {
        name: "id_ed25519".into(),
        fingerprint: FP_B.into(),
        public_line: ED.into(),
    }]));
    d.record(HostEvent::Loaded(Box::new(Ok(snap))));
}

fn buttons(modal: &Modal) -> Vec<(String, ButtonRole, bool)> {
    modal
        .rows
        .iter()
        .filter_map(|r| match r {
            ModalRow::Buttons { buttons, .. } => Some(buttons.clone()),
            _ => None,
        })
        .flatten()
        .map(|b| (b.key.clone(), b.role, b.enabled))
        .collect()
}

fn texts(modal: &Modal) -> Vec<String> {
    modal.rows.iter().map(ModalRow::text).collect()
}

fn checked(indices: &[usize]) -> Vec<(String, String)> {
    indices
        .iter()
        .map(|i| (format!("{ROW_PREFIX}{i}"), "true".to_string()))
        .collect()
}

#[test]
fn the_panel_is_a_remote_keys_panel_and_loading_offers_only_close() {
    let d = dialog();
    let modal = d.modal();
    assert_eq!(modal.purpose, ModalPurpose::RemoteKeys);
    assert!(modal.title.contains("web-01"), "{}", modal.title);
    let b = buttons(&modal);
    assert_eq!(b.len(), 1);
    assert_eq!(b[0].0, CLOSE);
}

#[test]
fn a_failed_read_names_the_error_and_offers_retry() {
    let mut d = dialog();
    d.record(HostEvent::Loaded(Box::new(Err(RemoteKeysError::new(
        Step::Connect,
        ErrorKind::Connect,
        "refused",
        ServerFileState::Unchanged,
    )))));
    let modal = d.modal();
    assert!(
        texts(&modal)
            .iter()
            .any(|t| t.contains("could not be reached")),
        "{:?}",
        texts(&modal)
    );
    assert!(buttons(&modal).iter().any(|(k, _, _)| k == RETRY));
}

#[test]
fn the_table_has_a_header_a_checkbox_row_per_key_and_the_badges_in_words() {
    let mut weak = key(FP_A, "ssh-rsa", Some(2048), "ci-runner");
    weak.flags = vec![KeyFlag::RsaShort(2048)];
    weak.session_key = true;
    let mut d = dialog();
    loaded(
        &mut d,
        snapshot(
            vec![weak, key(FP_B, "ssh-ed25519", None, "")],
            "deploy",
            "deploy",
        ),
    );
    let modal = d.modal();
    assert!(modal
        .rows
        .iter()
        .any(|r| matches!(r, ModalRow::ColumnHeader(_))));
    let choices: Vec<&ModalRow> = modal
        .rows
        .iter()
        .filter(|r| matches!(r, ModalRow::Choice { key, .. } if key.starts_with(ROW_PREFIX)))
        .collect();
    assert_eq!(choices.len(), 2);
    assert!(
        choices[0].text().contains("RSA 2048"),
        "{}",
        choices[0].text()
    );
    assert!(
        choices[1].text().contains("no comment"),
        "{}",
        choices[1].text()
    );
    // The badges stand in the row's Status cell, in words; only options (none
    // here) take a detail line.
    assert!(
        choices[0].text().contains("weak key"),
        "{}",
        choices[0].text()
    );
    assert!(
        choices[0].text().contains("this session's key"),
        "{}",
        choices[0].text()
    );
    assert!(
        choices[1].text().contains("not your key"),
        "{}",
        choices[1].text()
    );
}

#[test]
fn remove_is_the_danger_button_and_waits_for_a_checked_key() {
    let mut d = dialog();
    loaded(
        &mut d,
        snapshot(
            vec![
                key(FP_A, "ssh-ed25519", None, "a"),
                key(FP_B, "ssh-ed25519", None, "b"),
            ],
            "deploy",
            "deploy",
        ),
    );
    let remove = |d: &HostDialog| {
        buttons(&d.modal())
            .into_iter()
            .find(|(k, _, _)| k == REMOVE)
            .expect("remove")
    };
    let (_, role, enabled) = remove(&d);
    assert_eq!(role, ButtonRole::Danger);
    assert!(!enabled, "nothing is checked");
    let actions = d
        .modal()
        .rows
        .iter()
        .find_map(|r| match r {
            ModalRow::Buttons { buttons, .. } if buttons.iter().any(|b| b.key == REMOVE) => {
                Some(buttons.clone())
            }
            _ => None,
        })
        .expect("the action row");
    assert!(
        actions
            .iter()
            .find(|b| b.key == REMOVE)
            .expect("remove")
            .separated,
        "the destructive body action stands 24 px from its neighbour "
    );
    d.sync(&checked(&[1]));
    assert!(remove(&d).2, "a checked key enables it");
    let add = buttons(&d.modal())
        .into_iter()
        .find(|(k, _, _)| k == ADD)
        .expect("add");
    assert_eq!(add.1, ButtonRole::Primary);
}

#[test]
fn the_confirmation_repeats_the_key_and_defaults_to_cancel() {
    let mut d = dialog();
    loaded(
        &mut d,
        snapshot(
            vec![
                key(FP_A, "ssh-ed25519", None, "laptop"),
                key(FP_B, "ssh-ed25519", None, "ci"),
            ],
            "deploy",
            "deploy",
        ),
    );
    d.sync(&checked(&[0]));
    assert!(d.open_confirm());
    assert_eq!(*d.view(), HostView::Confirm);
    let modal = d.modal();
    let all = texts(&modal).join("\n");
    assert!(all.contains(FP_A), "{all}");
    assert!(all.contains("laptop"), "{all}");
    assert!(
        modal.title.contains("deploy@web-01"),
        "the title names the account and host: {}",
        modal.title
    );
    assert!(
        !all.contains("deploy@web-01"),
        "the body never repeats the title: {all}"
    );
    let ModalRow::Buttons {
        buttons: bs,
        selected,
    } = modal
        .rows
        .iter()
        .find(|r| matches!(r, ModalRow::Buttons { .. }))
        .expect("buttons")
    else {
        unreachable!()
    };
    assert_eq!(
        bs[*selected].key, CONFIRM_CANCEL,
        "Enter must never confirm a removal"
    );
    assert_eq!(bs[1].key, CONFIRM_OK);
    assert!(bs[1].enabled);
}

/// The remove question is a question with the count, the body names
/// the keys and caps at eight, then *and N more*.
#[test]
fn the_confirmation_asks_the_question_and_caps_the_names_at_eight() {
    let mut d = dialog();
    let keys: Vec<KeyRow> = (0..9)
        .map(|i| {
            key(
                &format!("SHA256:{i:0>43}"),
                "ssh-ed25519",
                None,
                &format!("key-{i}"),
            )
        })
        .collect();
    loaded(&mut d, snapshot(keys, "deploy", "deploy"));
    d.sync(&checked(&(0..9).collect::<Vec<_>>()));
    assert!(d.open_confirm());
    let modal = d.modal();
    assert_eq!(
        modal.title, "Remove 9 keys from deploy@web-01?",
        "the title is the question with the count"
    );
    let texts = texts(&modal);
    let key_lines: Vec<&String> = texts.iter().filter(|line| line.contains("key-")).collect();
    assert_eq!(key_lines.len(), 8, "eight names, not nine: {key_lines:?}");
    assert!(
        texts.iter().any(|line| line.contains("and 1 more.")),
        "the ninth is said as and 1 more: {texts:?}"
    );
    assert!(
        !texts.iter().any(|line| line.contains("Remove keys")),
        "the body never repeats the title: {texts:?}"
    );
}

#[test]
fn the_last_key_of_my_account_needs_the_other_way_in_box() {
    let mut d = dialog();
    let mut only = key(FP_A, "ssh-ed25519", None, "a");
    only.session_key = true;
    loaded(&mut d, snapshot(vec![only], "deploy", "deploy"));
    d.sync(&checked(&[0]));
    assert!(d.open_confirm());
    let ok = |d: &HostDialog| {
        buttons(&d.modal())
            .into_iter()
            .find(|(k, _, _)| k == CONFIRM_OK)
            .expect("ok")
            .2
    };
    assert!(!ok(&d), "disabled until the box is ticked");
    assert!(texts(&d.modal()).join("\n").contains("last key"));
    d.sync(&[(OTHER_WAY.to_string(), "true".to_string())]);
    assert!(ok(&d));
}

#[test]
fn the_add_form_validates_live_and_refuses_a_private_key() {
    let mut d = dialog();
    loaded(
        &mut d,
        snapshot(
            vec![key(FP_A, "ssh-ed25519", None, "a")],
            "deploy",
            "deploy",
        ),
    );
    d.open_add();
    assert_eq!(*d.view(), HostView::Add);
    let ok = |d: &HostDialog| {
        buttons(&d.modal())
            .into_iter()
            .find(|(k, _, _)| k == ADD_OK)
            .expect("ok")
            .2
    };
    assert!(ok(&d), "the first key of this machine is chosen and valid");
    d.needs_rebuild(&[
        (ADD_SOURCE.to_string(), "paste".to_string()),
        (
            ADD_PASTE.to_string(),
            "-----BEGIN OPENSSH PRIVATE KEY-----".to_string(),
        ),
    ]);
    assert!(!ok(&d));
    assert!(texts(&d.modal()).join("\n").contains("private key"));
    d.needs_rebuild(&[
        (ADD_SOURCE.to_string(), "paste".to_string()),
        (ADD_PASTE.to_string(), ED.to_string()),
    ]);
    assert!(ok(&d));
}

/// A disabled button says why in the foot's status text.
#[test]
fn a_disabled_add_button_says_why_in_the_footer() {
    let mut d = dialog();
    loaded(
        &mut d,
        snapshot(
            vec![key(FP_A, "ssh-ed25519", None, "a")],
            "deploy",
            "deploy",
        ),
    );
    d.open_add();
    let add_enabled = |d: &HostDialog| {
        buttons(&d.modal())
            .into_iter()
            .find(|(k, _, _)| k == ADD_OK)
            .expect("ok")
            .2
    };
    assert!(add_enabled(&d));
    assert_eq!(
        d.modal().footer_status,
        None,
        "an enabled Add needs no note"
    );
    d.needs_rebuild(&[
        (ADD_SOURCE.to_string(), "paste".to_string()),
        (ADD_PASTE.to_string(), String::new()),
    ]);
    assert!(!add_enabled(&d));
    assert_eq!(
        d.modal().footer_status.as_deref(),
        Some("Choose or paste a public key."),
        "the footer says why Add is disabled"
    );
    d.needs_rebuild(&[
        (ADD_SOURCE.to_string(), "paste".to_string()),
        (
            ADD_PASTE.to_string(),
            "-----BEGIN OPENSSH PRIVATE KEY-----".to_string(),
        ),
    ]);
    assert!(!add_enabled(&d));
    assert!(
        d.modal()
            .footer_status
            .as_deref()
            .is_some_and(|s| s.contains("private key")),
        "the footer repeats the refusal: {:?}",
        d.modal().footer_status
    );
}

#[test]
fn a_read_only_account_disables_its_actions_and_says_why() {
    let mut d = dialog();
    let mut snap = snapshot(
        vec![key(FP_A, "ssh-ed25519", None, "a")],
        "deploy",
        "deploy",
    );
    snap.current.editable = false;
    loaded(&mut d, snap);
    let bs = buttons(&d.modal());
    assert!(!bs.iter().find(|(k, _, _)| k == ADD).expect("add").2);
    assert!(!bs.iter().find(|(k, _, _)| k == REMOVE).expect("remove").2);
    assert_eq!(
        d.modal().footer_status.as_deref(),
        Some("This account cannot be edited by Emuterra (its name or home is not safe).")
    );
}

#[test]
fn root_sees_an_account_select_and_an_ordinary_user_does_not() {
    let mut root = dialog();
    loaded(
        &mut root,
        snapshot(vec![key(FP_A, "ssh-ed25519", None, "a")], "root", "deploy"),
    );
    assert!(root
        .modal()
        .rows
        .iter()
        .any(|r| matches!(r, ModalRow::Select { key, .. } if key == "account")));
    let mut user = dialog();
    loaded(
        &mut user,
        snapshot(
            vec![key(FP_A, "ssh-ed25519", None, "a")],
            "deploy",
            "deploy",
        ),
    );
    assert!(!user
        .modal()
        .rows
        .iter()
        .any(|r| matches!(r, ModalRow::Select { .. })));
    assert!(texts(&user.modal())
        .join("\n")
        .contains("Connected as deploy"));
}

#[test]
fn an_empty_account_says_so() {
    let mut d = dialog();
    loaded(&mut d, snapshot(Vec::new(), "deploy", "deploy"));
    assert!(texts(&d.modal())
        .join("\n")
        .contains("accepts no key logins"));
}

#[test]
fn a_refused_edit_reloads_and_says_what_the_server_holds() {
    let mut d = dialog();
    loaded(
        &mut d,
        snapshot(
            vec![key(FP_A, "ssh-ed25519", None, "a")],
            "deploy",
            "deploy",
        ),
    );
    d.record(HostEvent::Edited(Box::new(Err(RemoteKeysError::new(
        Step::Check,
        ErrorKind::Changed,
        "",
        ServerFileState::Unchanged,
    )))));
    // A read is asked for again; the answer arrives later.
    loaded(
        &mut d,
        snapshot(
            vec![key(FP_A, "ssh-ed25519", None, "a")],
            "deploy",
            "deploy",
        ),
    );
    let all = texts(&d.modal()).join("\n");
    assert!(all.contains("changed on the server"), "{all}");
    assert!(all.contains("unchanged"), "{all}");
}

#[test]
fn the_add_form_carries_its_own_account_select_only_for_root() {
    let mut root = dialog();
    loaded(
        &mut root,
        snapshot(vec![key(FP_A, "ssh-ed25519", None, "a")], "root", "deploy"),
    );
    root.open_add();
    let modal = root.modal();
    let account = modal
        .rows
        .iter()
        .find_map(|r| match r {
            ModalRow::Select {
                key,
                options,
                selected,
                ..
            } if key == ADD_ACCOUNT => Some((options[*selected].value.clone(), options.clone())),
            _ => None,
        })
        .expect("the add form's account select");
    assert_eq!(account.0, "deploy", "starts on the account the list shows");
    assert!(account.1.iter().any(|o| o.value == "root"));

    let mut user = dialog();
    loaded(
        &mut user,
        snapshot(
            vec![key(FP_A, "ssh-ed25519", None, "a")],
            "deploy",
            "deploy",
        ),
    );
    user.open_add();
    assert!(
        !user
            .modal()
            .rows
            .iter()
            .any(|r| matches!(r, ModalRow::Select { key, .. } if key == ADD_ACCOUNT)),
        "an ordinary user has no account select"
    );
}

#[test]
fn choosing_another_account_in_the_add_form_loads_it_and_the_result_names_it() {
    let mut d = dialog();
    loaded(
        &mut d,
        snapshot(vec![key(FP_A, "ssh-ed25519", None, "a")], "root", "deploy"),
    );
    d.open_add();
    let values = vec![(ADD_ACCOUNT.to_string(), "root".to_string())];
    assert!(d.needs_rebuild(&values));
    assert_eq!(d.pending_account(), Some("root"));
    assert_eq!(*d.view(), HostView::Add);
    let ok_enabled = |d: &HostDialog| {
        buttons(&d.modal())
            .into_iter()
            .find(|(k, _, _)| k == ADD_OK)
            .expect("add")
            .2
    };
    assert!(!ok_enabled(&d), "disabled while the account's keys load");
    loaded(&mut d, snapshot(Vec::new(), "root", "root"));
    assert!(
        d.modal().title.contains("root@web-01"),
        "{}",
        d.modal().title
    );
    assert!(ok_enabled(&d));
    assert!(d.confirm_add());
    d.record(HostEvent::Edited(Box::new(Ok(EditResult {
        removed: Vec::new(),
        added: Some(FP_B.to_string()),
        backup: None,
        server_state: ServerFileState::ChangedAndVerified,
        warnings: Vec::new(),
        dry_run: false,
    }))));
    loaded(&mut d, snapshot(Vec::new(), "root", "root"));
    let all = texts(&d.modal()).join("\n");
    assert!(
        all.contains("Added ") && all.contains(&format!("{FP_B} to root@web-01")),
        "the result sentence names the account the form named: {all}"
    );
}

#[test]
fn the_folder_setup_validates_another_account_and_disables_preview() {
    let preview_enabled = |d: &FolderDialog| {
        buttons(&d.modal())
            .into_iter()
            .find(|(k, _, _)| k == PREVIEW)
            .expect("preview")
            .2
    };
    let mut d = FolderDialog::for_capture();
    assert!(d.back());
    let modal = d.modal();
    let account_choice = modal.rows.iter().find_map(|r| match r {
        ModalRow::Select {
            key,
            options,
            selected,
            ..
        } if key == FOLDER_ACCOUNT => Some(options[*selected].value.clone()),
        _ => None,
    });
    assert_eq!(account_choice.as_deref(), Some("connected"));
    assert!(!modal
        .rows
        .iter()
        .any(|r| matches!(r, ModalRow::Input { key, .. } if key == FOLDER_ACCOUNT_NAME)));
    assert!(
        preview_enabled(&d),
        "the default connected account is valid"
    );

    let invalid = vec![
        (FOLDER_ACCOUNT.to_string(), "another".to_string()),
        (FOLDER_ACCOUNT_NAME.to_string(), "Bad Name".to_string()),
    ];
    assert!(d.needs_rebuild(&invalid));
    let modal = d.modal();
    assert!(modal
        .rows
        .iter()
        .any(|r| matches!(r, ModalRow::Input { key, .. } if key == FOLDER_ACCOUNT_NAME)));
    assert!(
        texts(&modal).join("\n").contains("valid account name"),
        "{:?}",
        texts(&modal)
    );
    assert!(
        !preview_enabled(&d),
        "no preview for an invalid account name"
    );

    let valid = vec![
        (FOLDER_ACCOUNT.to_string(), "another".to_string()),
        (FOLDER_ACCOUNT_NAME.to_string(), "deploy".to_string()),
    ];
    assert!(d.needs_rebuild(&valid));
    let modal = d.modal();
    assert!(!texts(&modal).join("\n").contains("valid account name"));
    assert!(preview_enabled(&d), "a valid account name enables Preview");

    // The account applies to removing too.
    let remove_invalid = vec![
        (FOLDER_OP.to_string(), "remove".to_string()),
        (FOLDER_FINGERPRINT.to_string(), FP_A.to_string()),
        (FOLDER_ACCOUNT.to_string(), "another".to_string()),
        (FOLDER_ACCOUNT_NAME.to_string(), "Bad Name".to_string()),
    ];
    d.needs_rebuild(&remove_invalid);
    assert!(!preview_enabled(&d));
    let mut remove_valid = remove_invalid;
    remove_valid[3].1 = "deploy".to_string();
    d.needs_rebuild(&remove_valid);
    assert!(preview_enabled(&d));
}

/// The panels this change touches fit at their default size, at their kind's
/// minimum (every button target stays inside the window) and at an enlarged size,
/// at 100 % and 150 % scale: nothing scrolls at the default or enlarged size.
#[test]
fn the_touched_panels_fit_at_default_minimum_and_enlarged_sizes_in_both_scales() {
    use emuterra_session::Settings;
    use emuterra_ui::chrome::{self, Band, ChromeConfig, DialogFacts, Hit, HitMap, Measurer};
    use emuterra_ui::modal::Modal;

    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads");

    let folder_modal = |account: Option<&str>| {
        let mut dialog = FolderDialog::for_capture();
        assert!(dialog.back());
        if let Some(name) = account {
            dialog.needs_rebuild(&[
                (FOLDER_ACCOUNT.to_string(), "another".to_string()),
                (FOLDER_ACCOUNT_NAME.to_string(), name.to_string()),
            ]);
        }
        dialog.modal()
    };
    let cases: Vec<(&str, Modal)> = vec![
        ("host add (root)", HostDialog::for_capture("add").modal()),
        (
            "host add advanced",
            HostDialog::for_capture("add-advanced").modal(),
        ),
        ("folder setup connected", folder_modal(None)),
        ("folder setup another valid", folder_modal(Some("deploy"))),
        (
            "folder setup another invalid",
            folder_modal(Some("Bad Name")),
        ),
        ("folder review", FolderDialog::for_capture().modal()),
    ];

    let check = |label: &str,
                 modal: &Modal,
                 cfg: &ChromeConfig,
                 m: &Measurer<'_>,
                 client: Band,
                 no_scroll: bool| {
        let kind = modal.kind();
        let facts = DialogFacts {
            modal,
            icon: emuterra_ui::icons::IconId("help"),
            scroll: 0.0,
            help_visible: true,
            kind,
            title: &modal.title,
        };
        let l = chrome::dialog_layout(client);
        let geo = chrome::with_dialog_frame(chrome::PanelFrame::Window { client }, kind, || {
            chrome::modal_geometry(&l, cfg, m, &modal.title, &modal.rows, 0, None)
        });
        if no_scroll {
            assert_eq!(
                geo.visible,
                modal.rows.len() - usize::from(geo.foot.is_some()),
                "{label}: `{}` scrolls in a {}x{} window at scale {}",
                modal.title,
                client.w,
                client.h,
                cfg.scale
            );
        }
        let mut hits = HitMap::blank(0.0, client);
        chrome::hit_dialog(m, cfg, &facts, client, &mut hits);
        let buttons = modal
            .rows
            .iter()
            .filter_map(|r| match r {
                ModalRow::Buttons { buttons, .. } => Some(buttons.len()),
                _ => None,
            })
            .sum::<usize>();
        let targets = hits
            .modal_buttons
            .iter()
            .filter(|s| matches!(s.hit, Hit::ModalButton(_)))
            .count();
        assert_eq!(
            targets, buttons,
            "{label}: {targets} of {buttons} button targets are in the window"
        );
        for spot in &hits.modal_buttons {
            let b = spot.band;
            assert!(
                b.x >= -0.5
                    && b.y >= -0.5
                    && b.x + b.w <= client.w + 0.5
                    && b.y + b.h <= client.h + 0.5,
                "{label}: a button target {b:?} is clipped at scale {} in {}x{}",
                cfg.scale,
                client.w,
                client.h
            );
        }
    };

    for scale in ["1.0", "1.5"] {
        let mut settings = Settings::default();
        settings.set("ui.ui_scale", scale).expect("a scale");
        let cfg = ChromeConfig::from_settings(&settings);
        let m = Measurer::new(&font, cfg.font_px);
        for (label, modal) in &cases {
            let kind = modal.kind();
            let facts = DialogFacts {
                modal,
                icon: emuterra_ui::icons::IconId("help"),
                scroll: 0.0,
                help_visible: true,
                kind,
                title: &modal.title,
            };
            let (w, h) = chrome::dialog_content_size(&m, &cfg, &facts);
            let (min_w, min_h) = kind.min_size();
            check(
                label,
                modal,
                &cfg,
                &m,
                Band {
                    x: 0.0,
                    y: 0.0,
                    w,
                    h,
                },
                true,
            );
            check(
                label,
                modal,
                &cfg,
                &m,
                Band {
                    x: 0.0,
                    y: 0.0,
                    w: w + 160.0 * cfg.scale,
                    h: h + 200.0 * cfg.scale,
                },
                true,
            );
            check(
                label,
                modal,
                &cfg,
                &m,
                Band {
                    x: 0.0,
                    y: 0.0,
                    w: min_w * cfg.scale,
                    h: min_h * cfg.scale,
                },
                false,
            );
        }
    }
}

/// Every catalogue key the view model and the dialog name exists in both
/// languages.
#[test]
fn every_sentence_is_in_both_catalogues() {
    const EN: &str = include_str!("../../../assets/i18n/en.ftl");
    const SR: &str = include_str!("../../../assets/i18n/sr-Latn.ftl");
    let sources = [
        include_str!("../../emuterra-viewmodel/src/remote_keys.rs"),
        include_str!("../src/remote_keys_dialog.rs"),
    ];
    let mut checked = 0;
    for source in sources {
        for part in source.split('"').skip(1).step_by(2) {
            if let Some(rest) = part.strip_prefix("remote-keys.") {
                if rest.chars().all(|c| c.is_ascii_lowercase() || c == '-') && !rest.is_empty() {
                    for (name, catalogue) in [("en", EN), ("sr-Latn", SR)] {
                        assert!(
                            catalogue
                                .lines()
                                .any(|l| l.starts_with(&format!("{part} = "))),
                            "{name} lacks `{part}`"
                        );
                    }
                    checked += 1;
                }
            }
        }
    }
    assert!(
        checked > 60,
        "only {checked} keys were found; the scan is broken"
    );
}

#[test]
fn each_badge_has_its_own_colour_and_its_words_stay() {
    use emuterra_ui::modal::{cell_runs, plain_cell, Tone};
    let mut weak = key(FP_A, "ssh-rsa", Some(2048), "ci-runner");
    weak.flags = vec![KeyFlag::RsaShort(2048)];
    weak.session_key = true;
    weak.options = "no-pty".into();
    let mut d = dialog();
    loaded(&mut d, snapshot(vec![weak], "deploy", "deploy"));
    let modal = d.modal();
    // The badges are the third cell of the key's row; the comment is last.
    let row = modal
        .rows
        .iter()
        .find_map(|r| match r {
            ModalRow::Choice { label, .. } => Some(label.as_str()),
            _ => None,
        })
        .expect("a key row");
    let notes = row
        .split(emuterra_ui::modal::CELL_SEPARATOR)
        .nth(2)
        .expect("a status cell");
    let runs = cell_runs(notes);
    let tone_of = |word: &str| {
        runs.iter()
            .find(|(_, text)| text.contains(word))
            .map(|(tone, _)| *tone)
    };
    assert_eq!(tone_of("weak key"), Some(Tone::Warning));
    assert_eq!(tone_of("this session's key"), Some(Tone::Accent));
    // The markers are never part of a word anyone reads or measures.
    assert_eq!(
        plain_cell(notes),
        "weak key · this session's key · not your key"
    );
}

#[test]
fn the_account_select_says_how_many_keys_each_account_has() {
    let mut root = dialog();
    let mut snap = snapshot(vec![key(FP_A, "ssh-ed25519", None, "a")], "root", "deploy");
    snap.accounts.push(AccountEntry {
        name: "backup".into(),
        editable: true,
        keys: None,
    });
    loaded(&mut root, snap);
    let modal = root.modal();
    let options = modal
        .rows
        .iter()
        .find_map(|r| match r {
            ModalRow::Select { key, options, .. } if key == "account" => Some(options),
            _ => None,
        })
        .expect("the account select");
    let label_of = |value: &str| {
        options
            .iter()
            .find(|o| o.value == value)
            .map(|o| o.label.clone())
    };
    assert_eq!(label_of("deploy").as_deref(), Some("deploy — keys: 2"));
    assert_eq!(label_of("backup").as_deref(), Some("backup"));
}

/// The colours a badge is drawn in read at 4.5:1 or better on the panel's own
/// surface in every theme (WCAG 2.2 AA, text): `warning` and the body text as
/// they are, and the accent as the painter chooses it (itself, or mixed towards
/// the body text where it falls short, as Solarized's does).
#[test]
fn badge_colours_reach_text_contrast_on_the_panel_in_every_theme() {
    use emuterra_session::themes::{contrast_ratio, Role, ALL_THEMES};
    let mut misses = Vec::new();
    for theme in ALL_THEMES {
        for role in [Role::Warning, Role::TextPrimary] {
            let got = contrast_ratio(theme.hex_of(role), theme.hex_of(Role::Surface1)).unwrap();
            if got < 4.5 {
                misses.push(format!("{theme} {role} on surface-1 is {got:.2}:1"));
            }
        }
    }
    assert!(misses.is_empty(), "{misses:#?}");
}

/// On the **result** page the foot is *Back* and then
/// *Close* at the far right (the answer that ends the flow is last), and
/// the footer's status describes the **result** — not what the next run would
/// change.
#[test]
fn the_folder_result_foot_is_back_then_close_and_its_status_is_the_result() {
    use emuterra_ui::modal::button_paint_order;
    let d = FolderDialog::for_capture_which("done");
    let modal = d.modal();
    let foot = modal
        .rows
        .iter()
        .find_map(|r| match r {
            ModalRow::Buttons { buttons, .. } => Some(buttons.clone()),
            _ => None,
        })
        .expect("the foot");
    let painted: Vec<String> = button_paint_order(&foot)
        .into_iter()
        .map(|i| foot[i].label.clone())
        .collect();
    assert_eq!(
        painted,
        vec!["Back".to_string(), "Close".to_string()],
        "the result page's foot: {painted:?}"
    );
    let status = modal.footer_status.expect("the footer says something");
    assert!(
        !status.contains("will change"),
        "the footer still describes the next run: {status}"
    );
    assert!(
        status.contains("changed") || status.contains("failed") || status.contains("skipped"),
        "the footer does not describe the result: {status}"
    );
}
