//! The server keys dialog's **account select**: choosing another account — with
//! the pointer, with the open list's keyboard, or by stepping the closed select
//! — lists **that** account's keys, switching back lists the first account's
//! again, a slow answer for an account the person has already left never
//! replaces the newer one, and an account whose file could not be read says so
//! (with *Copy details*) instead of looking empty.
//!
//! Every host, account and key here is fictional; nothing connects.

use emuterra_core::remote_keys::service::{
    AccountEntry, AccountSnapshot, FileSnapshot, KeyRow, Snapshot,
};
use emuterra_session::settings::Settings;
use emuterra_ui::chrome::Hit;
use emuterra_ui::modal::ModalRow;
use emuterra_ui::remote_keys_dialog::{Dialog, HostDialog, HostEvent, COPY_DETAILS, ROW_PREFIX};
use emuterra_viewmodel::remote_keys::State;

const SIZE: (u32, u32) = (1200, 800);

fn key(n: u8, comment: &str) -> KeyRow {
    let fp = format!(
        "SHA256:{}",
        std::iter::repeat_n(char::from(b'a' + n), 43).collect::<String>()
    );
    KeyRow {
        fingerprint: fp,
        key_type: "ssh-ed25519".into(),
        bits: None,
        comment: comment.into(),
        options: String::new(),
        line: format!("ssh-ed25519 AAAA {comment}"),
        cert_authority: false,
        flags: Vec::new(),
        local_name: None,
        session_key: false,
    }
}

/// The capture fixture's accounts (backup, deploy, root) with `account`'s keys.
fn snapshot_of(account: &str, keys: Vec<KeyRow>, error: Option<&str>) -> Snapshot {
    let count = |name: &str, n: usize| AccountEntry {
        name: name.into(),
        editable: true,
        keys: Some(n),
    };
    Snapshot {
        host: "web-01".into(),
        connected_as: "root".into(),
        is_root: true,
        accounts: vec![count("backup", 1), count("deploy", 2), count("root", 0)],
        hidden: 0,
        session_key_exact: true,
        current: AccountSnapshot {
            name: account.into(),
            editable: true,
            managed_by: None,
            target: Some(FileSnapshot {
                path: format!("/home/{account}/.ssh/authorized_keys"),
                sha256: Some("abc".into()),
                keys,
                unparsed: Vec::new(),
                permission_paths: Vec::new(),
                error: error.map(str::to_string),
            }),
            other_keys: 0,
        },
    }
}

fn app() -> emuterra_ui::TerminalApp {
    let settings = Settings::default();
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let mut app = emuterra_ui::TerminalApp::new(
        "remote-keys-accounts",
        std::ffi::OsString::from("/bin/sh"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
    .with_settings(&settings);
    assert!(app.remote_keys_for_capture("list"));
    app.refresh_hits(SIZE);
    app
}

fn host(app: &emuterra_ui::TerminalApp) -> &HostDialog {
    match app.remote_keys_dialog() {
        Some(Dialog::Host(d)) => d,
        _ => panic!("the host dialog is not open"),
    }
}

fn host_mut(app: &mut emuterra_ui::TerminalApp) -> &mut HostDialog {
    match app.remote_keys_dialog_mut() {
        Some(Dialog::Host(d)) => d,
        _ => panic!("the host dialog is not open"),
    }
}

/// The value the drawn account select shows, and its options.
fn account_select(app: &emuterra_ui::TerminalApp) -> Option<(usize, String, Vec<String>)> {
    app.modal_rows()
        .iter()
        .enumerate()
        .find_map(|(i, r)| match r {
            ModalRow::Select {
                key,
                options,
                selected,
                ..
            } if key == "account" => Some((
                i,
                options[*selected].value.clone(),
                options.iter().map(|o| o.value.clone()).collect(),
            )),
            _ => None,
        })
}

/// The comments of the key rows the panel draws.
fn listed(app: &emuterra_ui::TerminalApp) -> Vec<String> {
    host(app)
        .model()
        .rows()
        .iter()
        .map(|r| r.comment.clone())
        .collect::<Vec<_>>()
        .into_iter()
        .filter(|_| {
            app.modal_rows()
                .iter()
                .any(|r| matches!(r, ModalRow::Choice { key, .. } if key.starts_with(ROW_PREFIX)))
        })
        .collect()
}

/// Clicks the account select open, then clicks the option `account`.
fn click_account(app: &mut emuterra_ui::TerminalApp, account: &str) {
    let (row, _, options) = account_select(app).expect("the account select is drawn");
    let spot = app
        .hit_map()
        .modal_buttons
        .iter()
        .find(|s| s.hit == Hit::ModalSelect { row })
        .map(|s| s.band)
        .expect("the select has a target");
    app.click_at(spot.x + spot.w * 0.5, spot.y + spot.h * 0.5);
    app.refresh_hits(SIZE);
    let index = options
        .iter()
        .position(|o| o == account)
        .expect("the option");
    let layout = app
        .panel_select_popup_layout()
        .expect("the list is open on the screen");
    let band = layout
        .rows
        .iter()
        .find(|(i, _)| *i == index)
        .map(|(_, b)| *b)
        .expect("the option is drawn");
    app.click_at(band.x + band.w * 0.5, band.y + band.h * 0.5);
    app.refresh_hits(SIZE);
}

fn answer(app: &mut emuterra_ui::TerminalApp, snap: Snapshot) {
    host_mut(app).record(HostEvent::Loaded(Box::new(Ok(snap))));
    app.remote_keys_redraw_for_test();
    app.refresh_hits(SIZE);
}

#[test]
fn a_clicked_account_lists_that_accounts_keys_and_back_again() {
    let mut app = app();
    assert_eq!(account_select(&app).map(|s| s.1).as_deref(), Some("deploy"));

    click_account(&mut app, "backup");
    // The click asked for backup's keys: the dialog is reading them, and the
    // select keeps naming the account that was chosen (nothing jumps back).
    assert_eq!(*host(&app).model().state(), State::Loading);
    assert_eq!(host(&app).pending_account(), Some("backup"));
    assert_eq!(account_select(&app).map(|s| s.1).as_deref(), Some("backup"));

    answer(
        &mut app,
        snapshot_of("backup", vec![key(1, "backup-only")], None),
    );
    assert_eq!(listed(&app), vec!["backup-only".to_string()]);
    assert_eq!(account_select(&app).map(|s| s.1).as_deref(), Some("backup"));
    // The count the select shows for the account matches the list.
    assert_eq!(host(&app).model().summary().keys, 1);

    click_account(&mut app, "deploy");
    assert_eq!(host(&app).pending_account(), Some("deploy"));
    answer(
        &mut app,
        snapshot_of("deploy", vec![key(2, "deploy-a"), key(3, "deploy-b")], None),
    );
    assert_eq!(
        listed(&app),
        vec!["deploy-a".to_string(), "deploy-b".to_string()]
    );
}

#[test]
fn a_late_answer_for_an_account_already_left_is_dropped() {
    let mut app = app();
    click_account(&mut app, "backup");
    click_account(&mut app, "root");
    assert_eq!(host(&app).pending_account(), Some("root"));
    // backup's answer comes first: the person is on root now.
    answer(
        &mut app,
        snapshot_of("backup", vec![key(1, "backup-only")], None),
    );
    assert_eq!(*host(&app).model().state(), State::Loading);
    assert_eq!(account_select(&app).map(|s| s.1).as_deref(), Some("root"));
    answer(&mut app, snapshot_of("root", Vec::new(), None));
    assert_eq!(*host(&app).model().state(), State::Ready);
    assert_eq!(account_select(&app).map(|s| s.1).as_deref(), Some("root"));
    // An empty account says so in words.
    assert!(
        app.modal_rows()
            .iter()
            .any(|r| matches!(r, ModalRow::Text(t) if t.contains("No keys"))),
        "the empty account has no empty state"
    );
}

#[test]
fn an_unreadable_account_says_why_and_offers_copy_details() {
    let mut app = app();
    click_account(&mut app, "backup");
    answer(
        &mut app,
        snapshot_of("backup", Vec::new(), Some("Permission denied")),
    );
    let rows = app.modal_rows();
    assert!(
        !rows
            .iter()
            .any(|r| matches!(r, ModalRow::Text(t) if t.contains("No keys"))),
        "an unreadable file is not an empty account"
    );
    assert!(
        rows.iter().any(|r| matches!(
            r,
            ModalRow::InfoBar { text, tone: emuterra_ui::modal::Tone::Error }
                if text.contains("Permission denied")
        )),
        "the read error is shown as an error"
    );
    assert!(
        rows.iter().any(|r| matches!(
            r,
            ModalRow::Buttons { buttons, .. } if buttons.iter().any(|b| b.key == COPY_DETAILS)
        )),
        "the error offers Copy details"
    );
    assert!(host(&app)
        .error_text()
        .is_some_and(|t| t.contains("Permission denied")));
}

#[test]
fn the_keyboard_steps_the_account_and_the_list_follows() {
    use emuterra_termcore::{Key, KeyCode};
    let mut app = app();
    let (row, shown, options) = account_select(&app).expect("the account select");
    app.focus_modal_row(row);
    let next = &options[options.iter().position(|o| *o == shown).unwrap() + 1];
    let press = |app: &mut emuterra_ui::TerminalApp, code| {
        let took = app.modal_press(Key {
            code,
            shift: false,
            ctrl: false,
            alt: false,
        });
        app.refresh_hits(SIZE);
        took
    };
    // `Space` opens the list, `Down` moves its highlight, `Enter` chooses.
    assert!(press(&mut app, KeyCode::Char(' ')));
    assert!(app.panel_select_popup_layout().is_some(), "the list opened");
    assert!(press(&mut app, KeyCode::Down));
    assert!(press(&mut app, KeyCode::Enter));
    assert_eq!(host(&app).pending_account(), Some(next.as_str()));
    answer(&mut app, snapshot_of(next, vec![key(4, "root-key")], None));
    assert_eq!(listed(&app), vec!["root-key".to_string()]);
}
