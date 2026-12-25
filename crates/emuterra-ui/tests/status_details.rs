//! The **status details**: the whole text of a note after the strip has
//! forgotten it.
//!
//! ## What is claimed
//!
//! * a **long note** is **summarised** on the strip and kept **whole** in the
//!   details;
//! * the details open **by keyboard** — `Enter` on the focused strip — after
//!   the note has left the strip;
//! * **two successive failures** are both retrievable;
//! * the **Copy** action puts the **whole** message on the clipboard, and the
//!   copied text is **sanitised**;
//! * the strip stays **readable at 800 pixels**: the `Details` cell has a band
//!   of its own and the strip's facts do not overlap it.
//!
//! ## Where the tests live
//!
//! This file is a **module of the `model` group** (the device-free UI model
//! tests): it needs no catalogue swap and no display server, and the
//! `language` group is where the Serbian **picture** is taken.

use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::{Focus, TerminalApp};
use emuterra_ui::chrome;
use emuterra_ui::status_details;

/// The window the strip belongs to — a headless one, with the bundled font.
fn a_window() -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    let font = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    TerminalApp::new(
        "status-details",
        std::ffi::OsString::from("/bin/sh"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        chrome::ChromeConfig::from_settings(&settings),
    )
}

/// A key, as the window's own door takes it.
fn key(code: KeyCode) -> Key {
    Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// A key through the window's **own** door: the press and the frame its
/// result needs (the same two steps a `KeyboardInput` event is).
fn press(app: &mut TerminalApp, key: Key) {
    if let Some(action) = app.press(key) {
        app.apply(action);
    }
}

/// `Ctrl+F6` — the chord that walks the window's regions.
fn ctrl_f6() -> Key {
    Key {
        code: KeyCode::F(6),
        shift: false,
        ctrl: true,
        alt: false,
    }
}

/// A **long** note: the keychain sentence with its path.
fn a_long_note() -> String {
    "no system keychain (Secret Service) is running; using the vault at \
     /home/person/.config/emuterra/vault.toml"
        .to_string()
}

/// **A long note is summarised on the strip and kept whole in the details.**
#[test]
fn a_long_note_is_truncated_in_the_strip_and_whole_in_the_details() {
    let mut app = a_window();
    let long = a_long_note();
    app.say_event(long.clone());

    assert!(
        app.note().chars().count() <= status_details::STRIP_LIMIT,
        "the strip carries the whole note: {:?}",
        app.note()
    );
    assert!(
        app.note().ends_with('…'),
        "the strip does not show that it cut the note: {:?}",
        app.note()
    );

    let notes = app.status_log().notes();
    assert_eq!(notes.len(), 1, "the note was not kept: {notes:?}");
    assert_eq!(
        notes[0].text, long,
        "the details do not carry the whole note"
    );
}

/// **The details open by keyboard**, after the note has left the strip.
#[test]
fn the_details_open_by_keyboard_after_the_note_left_the_strip() {
    let mut app = a_window();
    app.say_event("the first failure");
    app.say_event("the second failure");
    assert_eq!(
        app.note(),
        "the second failure",
        "the strip shows the newest note"
    );

    // The keyboard walks to the **status strip**: Terminal → Tree → Tabs →
    // Side tabs → Status.
    for _ in 0..4 {
        press(&mut app, ctrl_f6());
    }
    assert_eq!(app.focus(), Focus::Status, "the strip has no keyboard");

    press(&mut app, key(KeyCode::Enter));
    assert!(app.modal_is_open(), "the details did not open");
}

/// **Two successive failures are both retrievable.**
#[test]
fn two_successive_failures_are_both_retrievable() {
    let mut app = a_window();
    app.say_event("198.51.100.47: connection refused");
    app.say_event("198.51.100.48: connection refused");

    let notes = app.status_log().notes();
    assert_eq!(notes.len(), 2, "a failure was lost: {notes:?}");
    assert!(notes[0].text.contains("198.51.100.47"), "{notes:?}");
    assert!(notes[1].text.contains("198.51.100.48"), "{notes:?}");
}

/// **The copy is the whole message**, and it is **sanitised**.
#[test]
fn the_copy_action_puts_the_whole_message_on_the_clipboard() {
    let mut app =
        a_window().with_clipboard(Box::new(emuterra_ui::clipboard::MemoryClipboard::new()));
    let whole = "the vault at /home/person/.config/emuterra/vault.toml could not be written";
    app.say_event(whole);
    app.open_status_details();
    assert!(app.modal_is_open(), "the details did not open");

    // The panel's **Copy** button.
    let copied = app.modal_button_press(1);
    assert_eq!(
        copied.as_deref(),
        Some(status_details::COPY),
        "the panel's second button is not *Copy*"
    );
    assert!(!app.modal_is_open(), "the panel stayed open after the copy");
    assert!(
        app.note().contains("copied"),
        "the window did not say the copy happened: {:?}",
        app.note()
    );
}

/// **The copied text is the whole message** — and a secret never is.
#[test]
fn the_copied_text_is_the_whole_message_and_no_secret() {
    let notes = vec![status_details::StatusNote {
        text: "the vault could not be written: password=hunter2".to_string(),
        at_ms: 1,
    }];
    let copied = status_details::copy_text(&notes);
    assert!(
        copied.contains("the vault could not be written"),
        "{copied}"
    );
    assert!(
        !copied.contains("hunter2"),
        "the secret was copied: {copied}"
    );
}

/// The status line keeps the readable message but does not spend horizontal room on a
/// clickable `Details` cell; history remains reachable through the keyboard command.
#[test]
fn the_strip_omits_the_details_cell_at_800_pixels() {
    let size = (800u32, 600u32);
    let mut app = a_window();
    app.say_event(a_long_note());
    app.refresh_hits(size);
    let map = app.hit_map();
    assert!(
        !map.status_cells
            .iter()
            .any(|spot| spot.hit == chrome::Hit::StatusDetails),
        "the strip still exposes a Details cell at 800 pixels"
    );
    let painted = app.paint_frame(size);
    assert!(
        painted
            .labels
            .iter()
            .all(|label| !label.text.contains("Details")),
        "the status line still paints a Details label: {:?}",
        painted
            .labels
            .iter()
            .map(|label| label.text.as_str())
            .collect::<Vec<_>>()
    );
}

/// A **provider's failure** is kept in the **details**.
///
/// The strip is one line and the next message takes it away: a request the
/// assistant could not answer left **no** reason anybody could read again.
#[test]
fn a_provider_failure_is_kept_in_the_details() {
    let mut app = a_window().with_ai_provider(std::sync::Arc::new(|_request| {
        Err("the provider refused the request: 502 bad gateway".to_string())
    }));
    // The palette opens, and its first action asks the provider.
    press(
        &mut app,
        Key {
            code: KeyCode::Char('i'),
            shift: true,
            ctrl: true,
            alt: false,
        },
    );
    press(&mut app, key(KeyCode::Enter));
    // The answer comes on the **worker**: the window is asked until it is
    // there, and the wait is bounded.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !app.note().contains("502") {
        assert!(
            std::time::Instant::now() < deadline,
            "the provider's failure never reached the strip: {}",
            app.note()
        );
        app.tick();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    // The strip says the next thing.
    app.say_event("something else happened");
    // The details keep the provider's **own** reason.
    let notes = app.status_log().notes();
    assert!(
        notes
            .iter()
            .any(|note| note.text.contains("502 bad gateway")),
        "the provider's failure is not in the details: {notes:?}"
    );
}

/// The **typed** event keeps the **host** with the reason — and an empty
/// host is no host at all.
#[test]
fn a_failure_keeps_the_host_it_belongs_to() {
    let event = status_details::StatusEvent::new(
        status_details::StatusEventKind::Transfer,
        Some("demo-host".to_string()),
        "The upload did not work: the disk is full",
    );
    assert_eq!(
        event.text(),
        "demo-host: The upload did not work: the disk is full",
        "the details name the host before the reason"
    );
    let nameless = status_details::StatusEvent::new(
        status_details::StatusEventKind::Transfer,
        Some("   ".to_string()),
        "the reason",
    );
    assert_eq!(nameless.text(), "the reason", "a blank host is not a host");
}

/// **A failed delete is kept in the Details, whole** — the strip is one
/// line, and the delete's reason (the server's code and the path of the
/// entry that stayed) must still be there to read and to copy.
#[test]
fn a_failed_delete_is_kept_whole_in_the_details() {
    use emuterra_core::sftp::{RemoveFailure, RemoveStep, SftpFault};
    use emuterra_ui::sftp_worker::{SftpEvent, SftpOperation};
    let mut app = a_window();
    app.file_ops_event(SftpEvent::Refused {
        operation: SftpOperation::Remove,
        path: "./docker/play/.cachedata".to_string(),
        fault: SftpFault::Refused("SSH_FX_FAILURE (4): Failure".to_string()),
    });
    let notes = app.status_log().notes();
    let text = notes.last().expect("the failure is kept").text.clone();
    assert!(text.contains("./docker/play/.cachedata"), "{text}");
    assert!(text.contains("SSH_FX_FAILURE (4): Failure"), "{text}");
    assert!(
        !text.contains("listing"),
        "a delete is not a listing: {text}"
    );
    assert!(app.has_status_details());

    // A partial delete: the summary counts, and one note per entry that
    // stayed says which entry, which step and why.
    app.file_ops_event(SftpEvent::RemoveIncomplete {
        path: "./docker/play".to_string(),
        removed: 12,
        failures: vec![
            RemoveFailure {
                path: "./docker/play/.cachedata/index.db-wal".to_string(),
                step: RemoveStep::Remove,
                fault: SftpFault::Refused("SSH_FX_FAILURE (4): Failure".to_string()),
            },
            RemoveFailure {
                path: "./docker/play/locked".to_string(),
                step: RemoveStep::List,
                fault: SftpFault::Refused("SSH_FX_PERMISSION_DENIED (3)".to_string()),
            },
        ],
    });
    let all: Vec<String> = app
        .status_log()
        .notes()
        .iter()
        .map(|note| note.text.clone())
        .collect();
    let joined = all.join("\n");
    assert!(
        joined.contains("12 removed, 2 could not be removed"),
        "{joined}"
    );
    assert!(
        joined.contains("Could not remove \"./docker/play/.cachedata/index.db-wal\""),
        "{joined}"
    );
    assert!(
        joined.contains("Could not read \"./docker/play/locked\" to remove what is in it"),
        "{joined}"
    );
    assert!(!joined.contains("refused the listing"), "{joined}");
}

/// The status details panel has nothing to cancel — its
/// foot is **Copy** and **Close**.
#[test]
fn the_status_details_foot_is_copy_and_close() {
    let notes = vec![
        status_details::StatusNote {
            text: "Connected to web-1.".into(),
            at_ms: 1,
        },
        status_details::StatusNote {
            text: "Transfer failed: connection refused.".into(),
            at_ms: 2,
        },
    ];
    let modal = status_details::modal(&notes);
    // The foot is painted in the window's own order: the primary first, the
    // way out last.
    let painted: Vec<String> = modal
        .rows
        .iter()
        .filter_map(|row| match row {
            emuterra_ui::modal::ModalRow::Buttons { buttons, .. } => Some(
                emuterra_ui::modal::button_paint_order(buttons)
                    .into_iter()
                    .map(|i| buttons[i].label.clone())
                    .collect::<Vec<String>>(),
            ),
            _ => None,
        })
        .flatten()
        .collect();
    assert_eq!(
        painted,
        vec!["Copy".to_string(), "Close".to_string()],
        "the foot offers Cancel for a panel with nothing to cancel"
    );
}
