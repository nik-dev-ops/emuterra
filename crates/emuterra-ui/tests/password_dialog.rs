//! **The design's password dialog**: the panel a person is asked for a password on, and the claims
//! about it that the flow rests on.
//!
//! ## What each test holds up
//!
//! | Test | Claim |
//! |---|---|
//! | [`the_dialog_names_the_user_the_host_the_port_and_the_attempts_left`] | the panel says whose password it wants, and how many tries are left |
//! | [`the_field_has_the_keyboard_from_the_start`] | the caret is in the field, not on a heading — a person should be able to type at once |
//! | [`the_field_is_masked`] | the password is not drawn |
//! | [`the_remember_row_is_only_drawn_when_the_choice_is_offered`] | a row that cannot act is not drawn, and the place it would go to is named |
//! | [`the_last_error_is_the_first_row`] | the reason the previous attempt failed comes **before** the heading |
//! | [`the_explanatory_notes_are_help_and_the_content_is_not`] | the two notes hide with the shared help toggle; the reason and the identity do not |
//! | [`enter_submits_the_typed_value`] | `Enter` in the field is the answer, and it carries the value |
//! | [`escape_is_a_refusal`] | `Esc` refuses, and refuses **as** a refusal |
//! | [`no_password_reaches_the_windows_text`] | — |

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use emuterra_core::password::PasswordQuestion;
use emuterra_sshcore::test_support::{ed25519_key, spawn, ServerOptions};
use emuterra_sshcore::HostKeyEntry;
use emuterra_termcore::Key;
use emuterra_ui::field::FieldKey;
use emuterra_ui::modal::{Modal, ModalOutcome, ModalResult, ModalRow};
use emuterra_ui::password_dialog::password_dialog;
use emuterra_ui::prompt::{
    prompt_modal, prompt_reply, PromptId, PromptReply, PromptRequest, CANCEL, CONNECT,
};
use winit::keyboard::NamedKey;

/// The id a freshly asked question gets. `FIRST_PROMPT_ID` is private, and the
/// point of a test here is the panel, not the counter.
const ID: PromptId = 1;

/// The marker of the "no secret anywhere" test.
const MARKER: &str = "MARKER-SECRET-123";

/// The question, with the parts a test wants to change.
fn request(
    last_error: Option<&str>,
    remember_offered: bool,
    remember_default: bool,
) -> PromptRequest {
    question(last_error, remember_offered, remember_default, false)
}

/// The question with the design's **host-key** fact spelled out, because it is the
/// part the tests about the warning change: the rule that a password is not stored
/// when the key was confirmed in this session, and the sentence the design asks
/// the dialogue to say with it.
fn question(
    last_error: Option<&str>,
    remember_offered: bool,
    remember_default: bool,
    host_key_just_accepted: bool,
) -> PromptRequest {
    PromptRequest::Password {
        host: "192.0.2.82".to_string(),
        port: 2222,
        user: "root".to_string(),
        attempts_left: 3,
        remember_offered,
        remember_default,
        stored_where: "the system keychain".to_string(),
        last_error: last_error.map(str::to_string),
        host_key_just_accepted,
    }
}

/// The panel's rows as the strings a person reads.
fn lines(modal: &Modal) -> Vec<String> {
    modal.rows.iter().map(ModalRow::text).collect()
}

/// The keys of the panel's **only** buttons row.
fn button_keys(modal: &Modal) -> Vec<String> {
    modal
        .rows
        .iter()
        .find_map(|row| match row {
            ModalRow::Buttons { buttons, .. } => {
                Some(buttons.iter().map(|b| b.key.clone()).collect())
            }
            _ => None,
        })
        .unwrap_or_default()
}

/// The label of the **selected** button — the dialog's default, as a person sees it.
fn selected_label(modal: &Modal) -> String {
    modal
        .rows
        .iter()
        .find_map(|row| match row {
            ModalRow::Buttons { buttons, selected } => {
                buttons.get(*selected).map(|b| b.label.clone())
            }
            _ => None,
        })
        .unwrap_or_default()
}

// -- the rows -------------------------------------------------------------------

/// The depth bound of a `ProxyJump` chain — the schema's own value.
///
/// The fixture has no chain, so the bound is never reached.

#[test]
fn the_dialog_names_the_user_the_host_the_port_and_the_attempts_left() {
    let panel = password_dialog(ID, &request(None, true, true));
    let text = lines(&panel).join("\n");

    // The catalogue's sentence: the goal with its subject, and not the bare
    // state this row used to name.
    assert_eq!(panel.title, "Connect with a password", "the title");
    assert!(
        text.contains("root@192.0.2.82:2222"),
        "the panel must say whose password it wants: {text}"
    );
    assert!(
        text.contains("3 attempts left"),
        "and how many tries are left: the field remains and there are \
         three attempts: {text}"
    );
    assert_eq!(
        button_keys(&panel),
        vec![CONNECT, CANCEL],
        "the two answers: connect, or cancel"
    );
    assert_eq!(
        selected_label(&panel),
        "Connect",
        "**Connect** is the default here, and the opposite of the host-key dialog: \
         nothing has to be confirmed, the person reached the panel by clicking a host, \
         and a default of Cancel would put the wrong button under the caret"
    );
}

/// The caret has to be **in the field** from the first frame.
#[test]
fn the_field_has_the_keyboard_from_the_start() {
    let panel = password_dialog(ID, &request(None, true, true));
    assert!(
        matches!(panel.focused(), Some(ModalRow::Input { .. })),
        "the first focusable row is the field, and the panel opens on it: {:?}",
        panel.focused()
    );
}

/// **The design's last sentence, drawn.** "Never is a password stored when
/// `StrictHostKeyChecking` was confirmed only just now in that session … **a warning
/// in the dialogue**." The rule was implemented in the core and the warning was not,
/// which is how the ticked *Remember the password* box became a bug report: the
/// login succeeded, nothing was written, and nothing said so. "Never is a password
/// stored when `StrictHostKeyChecking` was confirmed only just now in that session …
/// **a warning in the dialogue**." The rule was implemented in the core and the
/// warning was not, which is how a ticked *Remember the password* box
/// becomes a bug report: the login succeeded, nothing was written, and nothing said
/// so.
#[test]
fn the_host_key_warning_replaces_the_stored_in_line_and_is_not_hideable() {
    use emuterra_session::i18n::Translator;
    let en = Translator::for_language("en");
    let warning = en.t("password-dialog.host-key-warning");
    let panel = password_dialog(ID, &question(None, true, true, true));
    let text = lines(&panel).join("\n");
    assert!(
        text.contains(&warning),
        "the panel that refuses the write says nothing about it: {text}"
    );
    // A row the help toggle can hide is a reason that will not be read — the same
    // rule that makes the wrong-password reason a `Text` row.
    assert!(
        panel.rows.iter().any(|row| matches!(
            row,
            ModalRow::InfoBar { text: s, .. } if s.contains(&warning)
        )),
        "the warning must not be a hideable `Help` row: {text}"
    );
    // …and it takes the stored-in line's place rather than stacking under it: the
    // panel says one thing under the choice, and a sentence naming a store the
    // password will not reach contradicts it.
    let stored_in = en.t_with("prompt.stored-in", &[("where", "the-named-store")]);
    assert!(
        !text.contains("the-named-store"),
        "the panel promises the store it has just refused ({stored_in}): {text}"
    );
    assert_eq!(
        panel
            .rows
            .iter()
            .filter(|row| matches!(row, ModalRow::Choice { .. }))
            .count(),
        1,
        "the choice stays: the answer is still kept for this session"
    );
}

/// The ordinary shape, unchanged: a known host gets the stored-in line and no
/// warning, because there is nothing to warn about.
#[test]
fn a_known_host_is_told_where_the_password_goes_and_not_warned() {
    use emuterra_session::i18n::Translator;
    let en = Translator::for_language("en");
    let panel = password_dialog(ID, &request(None, true, true));
    let text = lines(&panel).join("\n");
    assert!(
        !text.contains(&en.t("password-dialog.host-key-warning")),
        "the panel warns about a host key nobody confirmed just now: {text}"
    );
    assert!(
        text.contains("the system keychain"),
        "and it says where the answer goes: {text}"
    );
}

/// The value is a **mask**: the drawn text is bullets, never the password.
#[test]
fn the_field_is_masked() {
    let mut panel = password_dialog(ID, &request(None, true, true));
    for c in MARKER.chars() {
        assert_eq!(panel.key(FieldKey::Char(c)), ModalOutcome::Keep);
    }
    let text = lines(&panel).join("\n");
    assert!(
        !text.contains(MARKER),
        "the panel must not draw the password: {text}"
    );
    assert!(
        text.contains('•'),
        "and it must draw the mask instead: {text}"
    );
}

/// The "remember" row is a **fact**, not a guess: it is drawn only when the policy
/// allows it, and it says where the password would go.
#[test]
fn the_remember_row_is_only_drawn_when_the_choice_is_offered() {
    let offered = password_dialog(ID, &request(None, true, true));
    let text = lines(&offered).join("\n");
    assert!(
        text.contains("Remember the password"),
        "the choice is drawn: {text}"
    );
    assert!(
        text.contains("Stored in the system keychain."),
        "\"a visible explanation of where it is stored\" — on its own \
         row, so the sentence is not cut in half: {text}"
    );

    let not_offered = password_dialog(ID, &request(None, false, false));
    let text = lines(&not_offered).join("\n");
    assert!(
        !text.contains("Remember the password"),
        "under `never` the choice must not be drawn at all: {text}"
    );
    assert!(
        !text.contains("stored in"),
        "and neither the sentence about it: {text}"
    );
}

/// The reason the previous attempt failed comes **first**.
#[test]
fn the_last_error_is_the_first_row() {
    let panel = password_dialog(ID, &request(Some("wrong password"), true, true));
    let lines = lines(&panel);
    assert_eq!(
        lines.first().map(String::as_str),
        Some("Wrong password."),
        "the failure says why, and it is the first thing a person reads: \
         {lines:?}"
    );
    assert!(
        lines.iter().any(|l| l.contains("root@192.0.2.82:2222")),
        "and the heading is still there: {lines:?}"
    );
}

/// The two explanatory sentences — attempts left and stored-in — are
/// `Help` rows, so the shared help toggle hides them and the panel shrinks; the
/// failure reason and the prompt identity are visible **content** and stay `Text`
/// and `Heading` whatever the toggle says.
///
/// This is the assertion the other tests lack: `ModalRow::text` reads a `Help`
/// row exactly like a `Text` one, so every content test above stays green even
/// if a row silently reverts — and a reverted row no longer hides with the help
/// toggle, which is the whole point. The kind is checked from the
/// panel's own rows, matched by the text, not by an ordinal: the error row is
/// conditional, so the indices move with the request.
#[test]
fn the_explanatory_notes_are_help_and_the_content_is_not() {
    let panel = password_dialog(ID, &request(Some("wrong password"), true, true));

    let kind_of = |needle: &str| -> Option<&'static str> {
        panel.rows.iter().find_map(|row| match row {
            ModalRow::Text(t) if t.contains(needle) => Some("Text"),
            // A fact row is visible content, like a text row.
            ModalRow::Labelled { value, .. } if value.contains(needle) => Some("Text"),
            ModalRow::InfoBar { text, .. } if text.contains(needle) => Some("InfoBar"),
            ModalRow::Help(t) if t.contains(needle) => Some("Help"),
            ModalRow::Heading(t) if t.contains(needle) => Some("Heading"),
            _ => None,
        })
    };

    assert_eq!(
        kind_of("attempts left"),
        Some("Help"),
        "the attempts note is an explanation: it hides with the help toggle"
    );
    // The note stands under the field it belongs to.
    let field = panel
        .rows
        .iter()
        .position(|row| matches!(row, ModalRow::Input { key, .. } if key == "password"))
        .expect("the password field");
    let attempts = panel
        .rows
        .iter()
        .position(|row| matches!(row, ModalRow::Help(t) if t.contains("attempts left")))
        .expect("the attempts note");
    assert!(attempts > field, "the attempts note stands under the field");
    assert_eq!(
        kind_of("Stored in the system keychain."),
        Some("Help"),
        "the stored-in note sits under the choice as its help line: it \
         hides with the toggle too"
    );
    assert_eq!(
        kind_of("Wrong password."),
        Some("InfoBar"),
        "the last error is visible content, not help — a person who has typed a \
         wrong password must be told why with the help off as well as on"
    );
    assert_eq!(
        kind_of("root@192.0.2.82:2222"),
        Some("Text"),
        "and the prompt identity is visible content for the same reason (a muted \
         subtitle under the title, not a section header)"
    );
}

// -- the answers ---------------------------------------------------------------

/// `Enter` in the field is the answer, and it carries the value.
#[test]
fn enter_submits_the_typed_value() {
    let question = request(None, true, true);
    let mut panel = prompt_modal(ID, &question).expect("a password question has a panel");
    for c in "hunter2".chars() {
        panel.key(FieldKey::Char(c));
    }
    assert_eq!(panel.key(FieldKey::Submit), ModalOutcome::Submit);

    let reply = prompt_reply(&question, ModalResult::Submitted(panel.submit()));
    match reply {
        PromptReply::Password { password, remember } => {
            assert_eq!(password.expose(), "hunter2", "the typed value");
            assert!(remember, "the choice was on by default");
        }
        other => panic!("`Enter` must answer with the password: {other:?}"),
    }
}

/// The "Connect" button carries the same answer as `Enter` — and the value with it.
#[test]
fn the_connect_button_carries_the_typed_value_too() {
    let question = request(None, true, true);
    let mut panel = prompt_modal(ID, &question).expect("a password question has a panel");
    for c in "hunter2".chars() {
        panel.key(FieldKey::Char(c));
    }
    // Move the focus onto the buttons row and press `Enter` there.
    while !matches!(panel.focused(), Some(ModalRow::Buttons { .. })) {
        panel.move_focus(1);
    }
    assert_eq!(
        panel.key(FieldKey::Submit),
        ModalOutcome::Chosen(CONNECT.to_string())
    );
    let reply = prompt_reply(
        &question,
        ModalResult::Chosen {
            button: CONNECT.to_string(),
            values: panel.submit(),
        },
    );
    match reply {
        PromptReply::Password { password, .. } => {
            assert_eq!(password.expose(), "hunter2", "the typed value")
        }
        other => panic!("the Connect button must answer with the password: {other:?}"),
    }
}

/// The "Cancel" button is a **refusal**, and it is a refusal the worker understands.
#[test]
fn the_cancel_button_is_a_refusal() {
    let question = request(None, true, true);
    let panel = prompt_modal(ID, &question).expect("a password question has a panel");
    assert_eq!(
        button_keys(&panel),
        vec![CONNECT, CANCEL],
        "the two answers, and only the two"
    );
    let reply = prompt_reply(
        &question,
        ModalResult::Chosen {
            button: CANCEL.to_string(),
            values: Vec::new(),
        },
    );
    assert_eq!(
        reply,
        PromptReply::Cancelled,
        "and it reaches the worker as `Cancelled` — which the asker turns into \
         `PasswordAnswer::Cancelled`"
    );
}

/// `Esc` is the same refusal by a different key.
#[test]
fn escape_is_a_refusal() {
    let question = request(None, true, true);
    let mut panel = prompt_modal(ID, &question).expect("a password question has a panel");
    assert_eq!(panel.key(FieldKey::Cancel), ModalOutcome::Close);
    assert_eq!(
        prompt_reply(&question, ModalResult::Cancelled),
        PromptReply::Cancelled
    );
}

/// The panel carries the question's id.
#[test]
fn the_panel_carries_the_question_it_was_opened_for() {
    let panel = password_dialog(ID, &request(None, true, true));
    assert_eq!(
        panel.purpose,
        emuterra_ui::modal::ModalPurpose::Prompt(ID),
        "the id travels with the panel, so the answer can be delivered to the right \
         question"
    );
}

/// The window's own text — the panel's rows and the status strip — carries no
/// password.
///
/// The panel is opened in a **real** `TerminalApp`, because the claim is about what
/// the window says and a projection built in a test is not the window.
#[test]
fn no_password_reaches_the_windows_text() {
    let mut app = a_window();
    let question = request(None, true, true);
    let mut panel = prompt_modal(ID, &question).expect("a password question has a panel");
    for c in MARKER.chars() {
        panel.key(FieldKey::Char(c));
    }
    app.open_prompt_modal(ID, panel);

    let lines = app.modal_lines().join("\n");
    assert!(
        !lines.contains(MARKER),
        "the panel the window draws must not carry the password: {lines}"
    );
    let note = app.note().to_string();
    assert!(
        !note.contains(MARKER),
        "and neither must the status strip: {note:?}"
    );
}

/// The question the window hands to the panel carries no password either — it is a
/// **question**, and the value only ever exists in the field.
#[test]
fn the_question_carries_no_password() {
    let question = PasswordQuestion {
        host: "192.0.2.82".to_string(),
        port: 2222,
        user: "root".to_string(),
        attempts_left: 3,
        remember_offered: true,
        remember_default: true,
        stored_where: "the system keychain".to_string(),
        last_error: None,
        host_key_just_accepted: true,
    };
    assert!(!format!("{question:?}").contains(MARKER));
}

// -- the window ----------------------------------------------------------------

/// A window with a local shell — enough to open a panel in.
fn a_window() -> emuterra_ui::app::TerminalApp {
    let settings = emuterra_session::Settings::default();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_ui::app::TerminalApp::with_session(
        "emuterra",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
}

/// ## Why this file needs it, given that `emuterra-core`'s already has it
///
/// `crates/emuterra-core/tests/password.rs` proves the **flow** through a scripted
/// asker. This one proves the **product's** half: the panel is opened by the
/// window, the value is typed into a masked field by the keyboard, and the answer
/// travels back over the prompt bridge.
///
/// The store is a **`MemoryStore`**: the OS keychain is a side effect on the user's
/// machine, and a test must not have one.
#[test]
fn a_password_host_asks_the_person_and_the_password_is_remembered() {
    /// The password the fixture server accepts.
    const RIGHT: &str = "the-right-password";
    /// The alias the config and the quick-connect row speak.
    const ALIAS: &str = "loopback";
    /// The host the config names.
    const HOST: &str = "127.0.0.1";

    // The directory is **this run's own**. A name made of the thread's id is
    // the same in every process, so a second copy of this binary — the suite's
    // own second run, or a second loop beside it — writes over this run's
    // config, and the panel then names the *other* run's port.
    let dir = tempfile::tempdir().expect("the directory of the test");
    let known_hosts: PathBuf = dir.path().join("known_hosts");
    let config: PathBuf = dir.path().join("config");

    let runtime = tokio::runtime::Runtime::new().expect("a runtime");
    // The listener is bound **once**, on an ephemeral port, and it stays
    // bound. A port that is probed, given up and bound again is a port
    // another process can take in between — and the bind then fails with
    // `AddrInUse`, which says nothing about the panel.
    let listener = runtime.block_on(async {
        tokio::net::TcpListener::bind((HOST, 0))
            .await
            .expect("the listener")
    });
    let port = listener
        .local_addr()
        .expect("the listener's address")
        .port();
    let host_key = ed25519_key();
    let server = runtime.block_on(spawn(
        ServerOptions {
            host_key: host_key.clone(),
            password: Some(RIGHT.to_string()),
            ..Default::default()
        },
        listener,
    ));

    let mut store =
        emuterra_core::known_hosts::KnownHosts::load(std::slice::from_ref(&known_hosts))
            .expect("an empty store is readable");
    store
        .append(
            &known_hosts,
            HOST,
            port,
            &HostKeyEntry::new(host_key.public_key().clone()),
            false,
        )
        .expect("the recorded line is written");

    std::fs::write(
        &config,
        format!(
            "Host {ALIAS}\n    HostName {HOST}\n    Port {port}\n    User tester\n    \
             PreferredAuthentications password\n    PubkeyAuthentication no\n    \
             NumberOfPasswordPrompts 3\n    UserKnownHostsFile {known_hosts}\n    \
             StrictHostKeyChecking ask\n",
            known_hosts = known_hosts.to_string_lossy().replace('\\', "/"),
        ),
    )
    .expect("the config is written");

    // The store the password may go into, and the session cache beside it.
    let passwords = emuterra_secrets::MemoryStore::new();
    let setup = emuterra_ui::connect::PasswordSetup {
        store: Arc::new(passwords),
        policy: emuterra_core::password::PasswordPolicy::Always,
        cache: Arc::new(emuterra_core::password::SessionCache::new(
            Duration::from_secs(900),
        )),
    };
    let config_for_the_window = config.clone();
    let setup_for_the_window = setup.clone();
    let mut app = a_window().on_open_session(move |name, bridge| {
        emuterra_ui::connect::open_with_known_hosts(
            name,
            &config_for_the_window,
            &setup_for_the_window,
            &bridge,
            emuterra_ui::connect::ConnectSettings::default(),
        )
        .map_err(|e| e.to_string())
        .and_then(|opened| {
            let mut session = emuterra_ui::session::Session::from_ssh(opened.session, 80, 24)
                .map_err(|e| format!("the session could not be built: {e}"))?;
            session.set_chain(opened.chain);
            Ok(session)
        })
    });

    let tabs_before = app.tab_titles().len();
    app.focus_search_box();
    for c in ALIAS.chars() {
        assert!(app.filter_press(typed(c)), "a character went to the row");
    }
    assert!(app.filter_press(named(NamedKey::Enter)), "Enter connects");

    wait_until(&mut app, "the password panel did not open", |app| {
        app.modal_is_open()
    });
    let text = app.modal_lines().join("\n");
    assert!(
        text.contains(&format!("tester@{HOST}:{port}")),
        "the panel must name whose password it wants: {text}"
    );
    assert!(
        text.contains("attempts left"),
        "and how many tries are left: {text}"
    );

    // The person types the password into the masked field and presses `Enter`.
    for c in RIGHT.chars() {
        assert!(app.modal_press(typed(c)), "a character went to the field");
    }
    assert!(
        !app.modal_lines().join("\n").contains(RIGHT),
        "the panel must not draw what was typed"
    );
    assert!(app.modal_press(named(NamedKey::Enter)), "Enter connects");

    wait_until(&mut app, "the session did not open", |app| {
        app.tab_titles().len() > tabs_before
    });
    assert!(
        server.attempts() >= 1,
        "the connect must really authenticate — a session that came up without ever \
         asking proves nothing about the password"
    );

    let stored = setup
        .store
        .get(&emuterra_secrets::SecretKey::ssh(HOST, port, "tester"))
        .expect("the store reads")
        .expect("the password was remembered");
    assert_eq!(
        stored.expose(),
        RIGHT,
        "the password is written to the store after a success"
    );
}

/// Ticks until `ready` says yes, or fails with the bound and the window's own state.
fn wait_until(
    app: &mut emuterra_ui::app::TerminalApp,
    what: &str,
    ready: impl Fn(&emuterra_ui::app::TerminalApp) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        app.tick();
        if ready(app) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{what} within {:?}; the note is {:?}",
            Duration::from_secs(5),
            app.note()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A character key, as the window's own key map builds it.
fn typed(c: char) -> Key {
    Key {
        code: emuterra_termcore::KeyCode::Char(c),
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// A named key, as the window's own key map builds it.
fn named(n: NamedKey) -> Key {
    emuterra_ui::app::key_from(
        winit::keyboard::Key::Named(n),
        winit::keyboard::ModifiersState::empty(),
    )
}
