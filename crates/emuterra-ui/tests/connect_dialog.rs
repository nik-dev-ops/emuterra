//! The **Connect dialog**.
//!
//! ## What this file is
//!
//! The Quick-connect field's long form: a panel that takes a host, a port, a
//! user, an auth mode and a "save as bookmark" switch, and connects.
//!
//! The claims are split in two, because they are two different claims:
//!
//! | Claim | Who proves it |
//! |---|---|
//! | the panel has a row for every field, and a wrong value is **refused with a reason** | the module's own functions, called directly |
//! | the **menu row** opens the panel, the panel **connects** with the values it collected, and the bookmark is **written through the store** | the window, driven with the window's own keys |
//!
//! The second half is driven through `modal_press` and the window's own key
//! map, because a claim about a panel that a test reached by calling its
//! private function is a claim about the copy.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use winit::keyboard::NamedKey;

use emuterra_session::Settings;
use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::{self, ChromeConfig};
use emuterra_ui::connect::ConnectTarget;
use emuterra_ui::connect_dialog::{self, ConnectRequest, Defaults};

/// The panel's values, as the panel hands them over.
fn values(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

/// A request as the panel would read it.
fn a_request() -> ConnectRequest {
    connect_dialog::read(
        &values(&[
            (connect_dialog::HOST, "web-1"),
            (connect_dialog::PORT, "2222"),
            (connect_dialog::USER, "deploy"),
            (connect_dialog::IDENTITY_FILE, "/tmp/fixture-key"),
            (connect_dialog::PROXY_JUMP, "ops@jump.example:2222"),
            (connect_dialog::AUTH_MODE, "ask"),
            (connect_dialog::LEGACY, "false"),
            (connect_dialog::SAVE, "false"),
            (connect_dialog::BOOKMARK_NAME, ""),
            (connect_dialog::FOLDER, ""),
        ]),
        &Defaults::default(),
    )
    .expect("the values are good")
}

// ── the panel's own rules ───────────────────────────────────────────────────

/// Every field has a row, and the rows are in order.
#[test]
fn the_panel_has_a_row_for_every_field() {
    let modal = connect_dialog::modal(&Defaults::default());
    let keys: Vec<&str> = modal
        .rows
        .iter()
        .filter_map(|r| match r {
            emuterra_ui::modal::ModalRow::Input { key, .. }
            | emuterra_ui::modal::ModalRow::Choice { key, .. }
            | emuterra_ui::modal::ModalRow::Select { key, .. } => Some(key.as_str()),
            _ => None,
        })
        .collect();
    // The **bookmark's own two fields** are a **disclosure**: they are there
    // when *Save as bookmark* is on (the panel the tree's *New session…*
    // opens) and **not** there when it is off.
    //
    // The reason is the popup rule: the *New session* form is eleven rows
    // long and a small window holds nine of them.
    assert_eq!(
        keys,
        vec![
            connect_dialog::HOST,
            connect_dialog::PORT,
            connect_dialog::USER,
            connect_dialog::PASSWORD,
            connect_dialog::AUTH_MODE,
            connect_dialog::IDENTITY_FILE,
            connect_dialog::SAVE,
        ],
        "every field, in order (the advanced two stand \
         in the closed expander)"
    );
    // The jump host and the legacy switch are the closed expander's rows: they are not
    // lost, the panel still submits them.
    let submitted = modal.submit();
    for key in [connect_dialog::PROXY_JUMP, connect_dialog::LEGACY] {
        assert!(
            submitted.iter().any(|(name, _)| name == key),
            "`{key}` is still a field of the panel"
        );
    }
}

/// The **Browse** button stands at the **end of the identity file's row**.
///
/// The unified design system: the field and the button that opens the
/// chooser share one row - the button is not on a row of its own under the
/// field.
#[test]
fn the_browse_button_stands_at_the_end_of_the_identity_row() {
    use emuterra_ui::chrome::{modal_row_band, modal_row_band_with};

    let settings = Settings::default();
    let cfg = ChromeConfig::from_settings(&settings);
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = fontdue::Font::from_bytes(font_bytes, fontdue::FontSettings::default())
        .expect("the font loads");
    let m = emuterra_ui::chrome::Measurer::new(&font, cfg.font_px);
    let modal = connect_dialog::modal(&Defaults::default());

    // The **field** row and the **button** row.
    let field_row = modal
        .rows
        .iter()
        .position(|row| {
            matches!(row, emuterra_ui::modal::ModalRow::Input { key, .. } if key == connect_dialog::IDENTITY_FILE)
        })
        .expect("the form has an identity file row");
    let button_row = field_row + 1;
    let geo = emuterra_ui::chrome::modal_geometry(
        &emuterra_ui::chrome::layout((1169, 635), &cfg),
        &cfg,
        &m,
        &modal.title,
        &modal.rows,
        0,
        None,
    );
    let field = modal_row_band(&geo, &cfg, &m, field_row).expect("the field row is drawn");
    let button =
        modal_row_band_with(&geo, &cfg, &m, button_row, &modal.rows).expect("the button is drawn");
    // The button stands at the **end** of the field's row: the same line, and
    // **after** the field — the field's band is already shortened by the
    // button and its gap, and a button at that band's end covered the path.
    assert!(
        (button.y - field.y).abs() < 1.0,
        "the button is on its own line: the field is at {field:?} and the button at {button:?}"
    );
    assert!(
        button.x >= field.x + field.w,
        "the button covers the field: the field is {field:?} and the button at {button:?}"
    );
}

/// The **New session form fits a small window** — every row of it.
///
/// ## The window the rule is measured on
///
/// The window is **1169 × 635**, and that is the **outer** size — the
/// one a person sets and the one the capture driver resizes to. The **client**
/// area is forty pixels shorter (the title bar and the frame), and the popup
/// rule is about the window a person sees.
///
/// The form is nine rows long with the disclosure closed, and it was eleven
/// before: the two bookmark rows were the ones that fell below the fold, and a
/// field that cannot be reached is a field nobody can fill in.
#[test]
fn the_new_session_form_fits_a_small_window() {
    use emuterra_ui::chrome::{layout, modal_geometry, Measurer};

    let settings = Settings::default();
    let cfg = ChromeConfig::from_settings(&settings);
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = fontdue::Font::from_bytes(font_bytes, fontdue::FontSettings::default())
        .expect("the font loads");
    let m = Measurer::new(&font, cfg.font_px);

    // The **outer** window: 1169 × 635, and the client area is forty pixels
    // shorter.
    for (outer_w, outer_h) in [(1169u32, 635u32), (1600, 900)] {
        let client_h = outer_h.saturating_sub(39);
        let l = layout((outer_w, client_h), &cfg);
        let modal = connect_dialog::modal(&Defaults::default());
        let geo = modal_geometry(&l, &cfg, &m, &title_of(&modal), &modal.rows, 0, None);
        let body_rows = modal
            .rows
            .iter()
            .take(
                modal
                    .rows
                    .iter()
                    .rposition(|row| matches!(row, emuterra_ui::modal::ModalRow::Buttons { .. }))
                    .unwrap_or(modal.rows.len()),
            )
            .count();
        assert_eq!(
            geo.visible, body_rows,
            "the New session form scrolls at {outer_w}x{outer_h}: {} of its {body_rows} \
             body rows are drawn",
            geo.visible
        );
        assert!(
            geo.foot_note.is_none(),
            "the New session form says where it is at {outer_w}x{outer_h}: {:?}",
            geo.foot_note
        );
    }
}

/// The title of a panel, for the geometry's own measure.
fn title_of(modal: &emuterra_ui::modal::Modal) -> String {
    modal.title_and_rows().0.to_string()
}
#[test]
fn the_bookmark_fields_are_a_disclosure_of_the_save_box() {
    let on = connect_dialog::modal_with(
        &Defaults::default(),
        &connect_dialog::Initial {
            save: true,
            ..Default::default()
        },
    );
    let keys: Vec<&str> = on
        .rows
        .iter()
        .filter_map(|r| match r {
            emuterra_ui::modal::ModalRow::Input { key, .. } => Some(key.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        keys.contains(&connect_dialog::BOOKMARK_NAME) && keys.contains(&connect_dialog::FOLDER),
        "the disclosure is not open: {keys:?}"
    );

    let off = connect_dialog::modal_with(
        &Defaults::default(),
        &connect_dialog::Initial {
            save: false,
            ..Default::default()
        },
    );
    let keys: Vec<&str> = off
        .rows
        .iter()
        .filter_map(|r| match r {
            emuterra_ui::modal::ModalRow::Input { key, .. } => Some(key.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        !keys.contains(&connect_dialog::BOOKMARK_NAME) && !keys.contains(&connect_dialog::FOLDER),
        "the disclosure is open although the box is off: {keys:?}"
    );
}

/// The password is masked, and it is not a part of what the bookmark is made of.
#[test]
fn the_password_is_masked_and_kept_out_of_the_bookmark() {
    let initial = connect_dialog::Initial {
        host: "web-1".to_string(),
        password: Some(emuterra_secrets::Secret::new("MARKER-SECRET-123")),
        save: true,
        ..Default::default()
    };
    let modal = connect_dialog::modal_with(&Defaults::default(), &initial);
    let masked = modal.rows.iter().any(|row| {
        matches!(row, emuterra_ui::modal::ModalRow::Input { key, field, .. }
            if key == connect_dialog::PASSWORD && field.is_masked())
    });
    assert!(masked, "the field shows no characters");

    let values = modal.submit();
    let typed = connect_dialog::password_of(&values).expect("the password was typed");
    assert_eq!(typed.expose(), "MARKER-SECRET-123");
    let request = connect_dialog::read(&values, &Defaults::default()).expect("good values");
    let bookmark = connect_dialog::bookmark_of(&request);
    assert!(!format!("{request:?}{bookmark:?}").contains("MARKER-SECRET-123"));

    let empty = connect_dialog::modal(&Defaults::default()).submit();
    assert!(connect_dialog::password_of(&empty).is_none());
}

#[test]
fn the_bookmark_folder_is_sized_as_text_not_as_a_filesystem_path() {
    assert_eq!(
        emuterra_ui::control_width::kind_for_key(connect_dialog::FOLDER),
        emuterra_ui::control_width::ControlKind::Text,
        "the bookmark group name should share the ordinary text field width"
    );
    assert_eq!(
        emuterra_ui::control_width::kind_for_key(connect_dialog::BOOKMARK_NAME),
        emuterra_ui::control_width::ControlKind::Text,
        "the two fields should use the same width rule"
    );
}

/// The panel's **own title** is a word and not a catalogue key.
///
/// The picture of the form page caught this: the first row of the connect
/// form drew `connect-dialog.title` — the **key** — where a person sees a
/// **word**. Every other row of the panel is translated, and the rule is
/// that the word the page draws comes from the catalogue in **both**
/// catalogues.
///
/// ## Why the **title** and not a heading
///
/// The heading is gone and the **title** is the one place the name is
/// written — so this test reads the title.
#[test]
fn the_heading_is_a_word_and_not_a_catalogue_key() {
    let modal = connect_dialog::modal(&Defaults::default());
    let title = modal.title.clone();
    assert_eq!(
        title,
        emuterra_session::tr!(connect_dialog::TITLE),
        "the title is the catalogue's word"
    );
    assert_ne!(
        title,
        connect_dialog::TITLE,
        "the title is not the catalogue's key"
    );
    // And the body does not repeat it.
    assert!(
        !modal.rows.iter().any(
            |row| matches!(row, emuterra_ui::modal::ModalRow::Heading(text)
                if text.trim().eq_ignore_ascii_case(title.trim()))
        ),
        "the body repeats the title: {rows:?}",
        rows = modal.rows
    );
}

/// The design's "Auth" is a **choice**, and the choices are the schema's own
/// list.
///
/// ## Why this is a test and not a look at the code
///
/// Because the row used to be a **field to type into**, and a field is a
/// promise the person can break: `as` is not a mode, and the panel refused it
/// — after the person had typed it. A `Select` cannot be misspelled, and the
/// list it offers is the schema's, so a mode the schema grows is a mode this
/// panel offers.
#[test]
fn the_auth_mode_is_a_select_over_the_schemas_list() {
    let modal = connect_dialog::modal(&Defaults::default());
    let row = modal
        .rows
        .iter()
        .find_map(|r| match r {
            emuterra_ui::modal::ModalRow::Select {
                key,
                options,
                selected,
                ..
            } if key == connect_dialog::AUTH_MODE => Some((options, *selected)),
            _ => None,
        })
        .expect("the auth mode is a row of choices");

    let values: Vec<&str> = row.0.iter().map(|o| o.value.as_str()).collect();
    assert_eq!(
        values,
        connect_dialog::auth_modes(),
        "the options are the schema's own list, and not a list written out here"
    );
    assert_eq!(
        row.0[row.1].value,
        Defaults::default().auth_mode,
        "and it starts on the schema's own default"
    );
}

/// The **legacy** row is a switch, and it is off unless the product says
/// otherwise.
#[test]
fn the_legacy_row_is_a_switch_and_it_is_off_by_default() {
    let modal = connect_dialog::modal(&Defaults::default());
    // The switch stands in the advanced expander, closed: its value is in the submission.
    let row = modal
        .submit()
        .into_iter()
        .find(|(key, _)| key == connect_dialog::LEGACY)
        .map(|(_, value)| value == "true")
        .expect("the legacy row is a switch");
    assert!(
        !row,
        "the weak algorithms are off until somebody asks for them"
    );
}

/// The keyboard starts in the host field.
#[test]
fn the_first_focusable_row_is_the_host() {
    let modal = connect_dialog::modal(&Defaults::default());
    assert!(
        matches!(
            modal.focused(),
            Some(emuterra_ui::modal::ModalRow::Input { key, .. })
                if key == connect_dialog::HOST
        ),
        "a panel whose first keypress goes somewhere else is a panel a person hunts in"
    );
}

/// An empty host is refused, and the reason names the field.
#[test]
fn an_empty_host_is_refused_and_the_reason_names_it() {
    let why = connect_dialog::read(&values(&[]), &Defaults::default())
        .expect_err("an empty host cannot be connected to")
        .to_string();
    assert!(why.contains("host"), "the reason names the field: {why}");
}

/// A port that is not a port is refused.
#[test]
fn a_port_that_is_not_a_port_is_refused() {
    for bad in ["not-a-port", "70000", "0"] {
        let why = connect_dialog::read(
            &values(&[(connect_dialog::HOST, "web-1"), (connect_dialog::PORT, bad)]),
            &Defaults::default(),
        )
        .expect_err("a port that is not a port is refused")
        .to_string();
        assert!(why.contains("port"), "the reason names the field: {why}");
    }
}

/// An empty port is the **default** port, and an empty user is "the config's".
#[test]
fn an_unset_port_is_the_default_and_an_unset_user_is_the_config_s() {
    let request = connect_dialog::read(
        &values(&[(connect_dialog::HOST, "web-1")]),
        &Defaults::default(),
    )
    .expect("the values are good");
    assert_eq!(
        request.port,
        emuterra_sshconf::defaults::DEFAULT_SSH_PORT,
        "an unset port is the protocol's default, not another number"
    );
    assert_eq!(request.user, "", "an unset user is the config's");
}

/// An auth mode the schema does not have is refused, and the reason **names the
/// modes there are**.
#[test]
fn an_auth_mode_the_schema_does_not_have_is_refused() {
    let why = connect_dialog::read(
        &values(&[
            (connect_dialog::HOST, "web-1"),
            (connect_dialog::AUTH_MODE, "as"),
        ]),
        &Defaults::default(),
    )
    .expect_err("a mode this build does not have is refused")
    .to_string();
    for mode in connect_dialog::auth_modes() {
        assert!(why.contains(mode), "the reason names `{mode}`: {why}");
    }
}

/// The schema's list of modes and the password policy's names are **one list**.
#[test]
fn the_schema_s_modes_and_the_password_policy_agree() {
    for mode in connect_dialog::auth_modes() {
        assert!(
            emuterra_core::password::PasswordPolicy::from_mode(mode).is_some(),
            "`{mode}` is in the schema's list and the policy does not know it"
        );
    }
    for mode in ["always", "ask", "never"] {
        assert!(
            connect_dialog::auth_modes().contains(&mode),
            "`{mode}` is a mode the policy knows and the schema does not have"
        );
    }
}

/// The bookmark carries **every** field the panel took.
#[test]
fn the_saved_bookmark_carries_every_field() {
    let request = a_request();
    let bookmark = connect_dialog::bookmark_of(&request);
    assert_eq!(
        bookmark.name, "web-1",
        "an unnamed bookmark is the host's name"
    );
    assert_eq!(bookmark.hostname, "web-1");
    assert_eq!(bookmark.port, 2222);
    assert_eq!(bookmark.user, "deploy");
    assert_eq!(bookmark.identity_file.as_deref(), Some("/tmp/fixture-key"));
    assert_eq!(
        bookmark
            .passthrough
            .get("proxy_jump")
            .and_then(toml::Value::as_str),
        Some("ops@jump.example:2222")
    );
    assert_eq!(
        bookmark.auth.mode, "ask",
        "the auth mode is the policy's name"
    );
}

#[test]
fn the_proxy_jump_field_starts_with_the_supplied_value() {
    let modal = connect_dialog::modal_with(
        &Defaults::default(),
        &connect_dialog::Initial {
            proxy_jump: "ops@jump.example:2222,backup.example".into(),
            ..Default::default()
        },
    );
    assert_eq!(
        modal
            .submit()
            .into_iter()
            .find(|(key, _)| key == connect_dialog::PROXY_JUMP)
            .map(|(_, value)| value)
            .as_deref(),
        Some("ops@jump.example:2222,backup.example")
    );
}

/// Saving writes the bookmark **through the store**.
#[test]
fn saving_writes_the_bookmark_through_the_store() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("bookmarks.toml");
    let store = emuterra_session::bookmarks::BookmarkStore::new(path.clone());

    let saved = connect_dialog::save(&store, &a_request()).expect("the bookmark is saved");

    let all = store.load().expect("the store reads");
    assert_eq!(all.len(), 1, "one bookmark: {all:?}");
    assert_eq!(all[0].name, saved.name);
    assert_eq!(all[0].hostname, "web-1");
    assert_eq!(all[0].port, 2222);
    assert_eq!(all[0].user, "deploy");
    assert_eq!(
        all[0]
            .passthrough
            .get("proxy_jump")
            .and_then(toml::Value::as_str),
        Some("ops@jump.example:2222")
    );
    assert_eq!(all[0].auth.mode, "ask");
}

/// A name that is **taken** is refused, and the bookmark that is there is not
/// overwritten — the CLI's rule, for the CLI's reason.
#[test]
fn a_name_that_is_taken_is_refused_and_nothing_is_overwritten() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("bookmarks.toml");
    let store = emuterra_session::bookmarks::BookmarkStore::new(path.clone());

    let mut first = a_request();
    first.bookmark_name = "web-1".to_string();
    connect_dialog::save(&store, &first).expect("the first bookmark is saved");

    let mut second = a_request();
    second.bookmark_name = "web-1".to_string();
    second.user = "somebody-else".to_string();
    let why = connect_dialog::save(&store, &second)
        .expect_err("the name is taken")
        .to_string();
    let why = why.to_string();
    assert!(why.contains("web-1"), "the reason names it: {why}");

    let all = store.load().expect("the store reads");
    assert_eq!(all.len(), 1, "still one bookmark: {all:?}");
    assert_eq!(
        all[0].user, "deploy",
        "and it is the one that was there, not the one that was refused"
    );
}

// ── the window ──────────────────────────────────────────────────────────────

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn bindings() -> emuterra_ui::app::Bindings {
    emuterra_ui::app::Bindings::from_settings(&emuterra_session::Settings::default())
        .expect("the default bindings parse")
}

/// A window with one local shell and one host row.
fn an_app() -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    TerminalApp::with_session(
        "emuterra",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        bindings(),
        60,
        ChromeConfig::from_settings(&settings),
    )
    .with_tree(
        chrome::session_tree(&["gitlab-1".to_string()], None),
        "emuterra",
    )
}

/// A character, as the window's own key map builds it.
fn typed(c: char) -> emuterra_termcore::Key {
    emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Char(c),
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// A named key, as the window's own key map builds it.
fn named(n: winit::keyboard::NamedKey) -> emuterra_termcore::Key {
    emuterra_ui::app::key_from(
        winit::keyboard::Key::Named(n),
        winit::keyboard::ModifiersState::empty(),
    )
}

/// Waits for `what` to become true, with a **bound**.
///
/// Every wait in this repository is bounded: a test that waits for ever turns a
/// failure into a hung suite, and the failure this file exists to catch is
/// exactly the one that would hang.
fn wait_until(app: &mut TerminalApp, what: &str, mut ready: impl FnMut(&TerminalApp) -> bool) {
    let bound = Instant::now() + Duration::from_secs(5);
    while Instant::now() < bound {
        if ready(app) {
            return;
        }
        app.tick();
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("{what}");
}

/// The product's **never** wins: a session cannot make the program store a
/// password the product does not store.
#[test]
fn the_product_s_never_wins_over_a_session_s_own_mode() {
    let store = || -> Arc<dyn emuterra_secrets::SecretStore> {
        Arc::new(emuterra_secrets::MemoryStore::new())
    };
    let cache = || {
        Arc::new(emuterra_core::password::SessionCache::new(
            Duration::from_secs(60),
        ))
    };
    let never = emuterra_ui::connect::PasswordSetup {
        store: store(),
        policy: emuterra_core::password::PasswordPolicy::Never,
        cache: cache(),
    };
    assert_eq!(
        never
            .with_policy(Some(emuterra_core::password::PasswordPolicy::Ask))
            .policy,
        emuterra_core::password::PasswordPolicy::Never,
        "the product's never is the product's"
    );

    // The other way round is free: a session may refuse to store a password
    // the product would have stored.
    let always = emuterra_ui::connect::PasswordSetup {
        store: store(),
        policy: emuterra_core::password::PasswordPolicy::Always,
        cache: cache(),
    };
    assert_eq!(
        always
            .with_policy(Some(emuterra_core::password::PasswordPolicy::Never))
            .policy,
        emuterra_core::password::PasswordPolicy::Never,
        "and a session may ask for less than the product asks for"
    );
}

/// The **menu row** holds a **New session…** row, and it is **built**.
#[test]
fn the_sessions_menu_has_a_new_session_row_and_it_is_built() {
    let menu = emuterra_ui::menu_bar::menu("Sessions").expect("the Sessions menu");
    let row = menu
        .entries
        .iter()
        .find(|e| e.label_key == "menu-sessions.new-session")
        .expect("the Sessions menu holds a New session… row");
    assert_eq!(row.action, chrome::ChromeAction::NewSession);
    assert!(
        row.disabled_reason().is_none(),
        "the row is built, so it is not drawn disabled: {:?}",
        row.disabled_reason()
    );
}

/// Choosing the row opens the **panel**.
#[test]
fn choosing_the_row_opens_the_connect_dialog() {
    let mut app = an_app();
    assert!(app.run_chrome_action(chrome::ChromeSource::Menu, "Sessions"));
    let row = app
        .open_menu_rows()
        .iter()
        .position(|r| r.label == "New session…")
        .expect("the open menu holds the row");
    assert!(app.choose_menu_bar_row(row), "the row acts");
    assert!(
        app.connect_dialog_is_open(),
        "and the panel it opens is the Connect dialog"
    );
    assert_eq!(
        app.modal_title(),
        emuterra_session::tr!(connect_dialog::TITLE),
        "the panel says what it is"
    );
}

/// A value that is refused keeps the **panel** open and says why.
#[test]
fn a_refused_value_keeps_the_panel_open_and_says_why() {
    let mut app = an_app();
    app.open_connect_dialog();
    assert!(
        app.press(named(NamedKey::Enter)).is_none(),
        "Enter is the page's key"
    );
    assert!(
        app.connect_dialog_is_open(),
        "a form that closed on a wrong value loses what was typed"
    );
    assert!(
        app.note().contains("host"),
        "and the reason is in the status strip: {:?}",
        app.note()
    );
}

/// The panel connects with the **values it collected**.
#[test]
fn the_dialog_connects_with_the_values_it_collected() {
    let seen: Arc<Mutex<Vec<ConnectTarget>>> = Arc::new(Mutex::new(Vec::new()));
    let recorder = seen.clone();
    let mut app = an_app().on_open_session(move |target, _bridge| {
        recorder
            .lock()
            .expect("the mutex is not poisoned")
            .push(target.clone());
        Err("this test opens no session".to_string())
    });

    app.open_connect_dialog();
    // The window has a size: a **list** needs room to be drawn in, and the
    // panel's own geometry is measured against the window.
    app.refresh_hits((1400, 900));
    for c in "web-1".chars() {
        assert!(
            app.press(typed(c)).is_none(),
            "a character went to the field"
        );
    }
    // The port: the field starts with the default, so it is cleared first.
    // **Eight** backspaces for a two-digit default: the extra ones do nothing
    // at the start of an empty field, and a number written out here would be
    // wrong the day the default changes.
    assert!(app.press(named(NamedKey::ArrowDown)).is_none());
    for _ in 0..8 {
        assert!(app.press(named(NamedKey::Backspace)).is_none());
    }
    for c in "2222".chars() {
        assert!(
            app.press(typed(c)).is_none(),
            "a character went to the field"
        );
    }
    // The user.
    assert!(app.press(named(NamedKey::ArrowDown)).is_none());
    for c in "deploy".chars() {
        assert!(
            app.press(typed(c)).is_none(),
            "a character went to the field"
        );
    }
    // The identity file is an optional override; leave it empty here.
    // *Identity file* follows Auth mode, so the next stop is Auth mode. The auth
    // mode (*Identity file* follows it in Sign-in): a **row of choices**,
    // so it is chosen from the **shared list** and not typed. It starts on the
    // schema's default (`always`), and `ask` is the next one. The password
    // field stands between the two.
    assert!(app.press(named(NamedKey::ArrowDown)).is_none());
    assert!(app.press(named(NamedKey::ArrowDown)).is_none());
    assert!(
        app.press(named(NamedKey::ArrowRight)).is_none(),
        "the arrow opens the list"
    );
    assert!(
        app.press(named(NamedKey::ArrowDown)).is_none(),
        "the list's own arrow moves the highlight"
    );
    assert!(
        app.press(named(NamedKey::Enter)).is_none(),
        "the list chooses the highlighted option"
    );
    assert!(
        app.modal_lines().join("\n").contains("Save password: Ask"),
        "the row says which mode is chosen: {:?}",
        app.modal_lines()
    );

    // The jump host is an optional value in the advanced expander after the auth
    // choice: Identity file and its Browse… button stand between them; then the
    // header, opened with Space, then its field.
    assert!(app.press(named(NamedKey::ArrowDown)).is_none());
    assert!(app.press(named(NamedKey::ArrowDown)).is_none());
    assert!(app.press(named(NamedKey::ArrowDown)).is_none());
    assert!(app.press(typed(' ')).is_none(), "space opens the expander");
    assert!(app.press(named(NamedKey::ArrowDown)).is_none());
    for c in "relay.example".chars() {
        assert!(app.press(typed(c)).is_none());
    }

    assert!(
        app.press(named(NamedKey::Enter)).is_none(),
        "Enter is the page's key"
    );

    wait_until(&mut app, "the connector was never called", |_| {
        !seen.lock().expect("the mutex is not poisoned").is_empty()
    });
    let targets = seen.lock().expect("the mutex is not poisoned").clone();
    let target = &targets[0];
    assert_eq!(target.name, "web-1", "the host the person typed");
    assert_eq!(target.port, Some(2222), "and the port they gave");
    assert_eq!(target.user.as_deref(), Some("deploy"), "and the user");
    assert_eq!(
        target.command_line,
        [("ProxyJump".to_string(), "relay.example".to_string())],
        "and the jump chain the person entered"
    );
    assert_eq!(
        target.policy,
        Some(emuterra_core::password::PasswordPolicy::Ask),
        "and the auth mode they chose, as the policy the connect uses"
    );
}

/// **The key the person named in the dialog is the key the connect offers**
/// (the dialog's half of it).
///
/// The identity row is a path, and on a Windows desktop it is a path with a
/// space and with letters that are not ASCII: `C:\Users\Ana\Kľúče s medzerou\id
/// ed25519`. The dialog used to collect it, write it into the bookmark, and then
/// dial the connect **without** it — so the field did nothing until the person
/// saved the host and came back to it. The recorded target is the proof: the
/// directive is there, it is the **first** one (a `IdentityFile` accumulates,
/// and the host's own value is above the file's), and its value is the typed
/// path byte for byte.
#[test]
fn a_key_typed_into_the_dialog_is_the_key_the_dialog_connects_with() {
    let seen: Arc<Mutex<Vec<ConnectTarget>>> = Arc::new(Mutex::new(Vec::new()));
    let recorder = seen.clone();
    let mut app = an_app().on_open_session(move |target, _bridge| {
        recorder
            .lock()
            .expect("the mutex is not poisoned")
            .push(target.clone());
        Err("this test opens no session".to_string())
    });

    app.open_connect_dialog();
    app.refresh_hits((1400, 900));
    for c in "web-1".chars() {
        assert!(
            app.press(typed(c)).is_none(),
            "a character went to the field"
        );
    }
    // Down over the port, the user, the password and the auth mode to the
    // **identity file**, and type the path the way a person pastes it out of
    // Explorer.
    for _ in 0..5 {
        assert!(app.press(named(NamedKey::ArrowDown)).is_none());
    }
    let path = r"C:\Users\Ana\Kľúče s medzerou\id ed25519";
    for c in path.chars() {
        assert!(
            app.press(typed(c)).is_none(),
            "the path went into the identity field one character at a time"
        );
    }
    assert!(
        app.press(named(NamedKey::Enter)).is_none(),
        "Enter is the page's key"
    );

    wait_until(&mut app, "the connector was never called", |_| {
        !seen.lock().expect("the mutex is not poisoned").is_empty()
    });
    let targets = seen.lock().expect("the mutex is not poisoned").clone();
    let target = &targets[0];
    assert_eq!(
        target
            .command_line
            .first()
            .map(|(key, _)| key.as_str())
            .unwrap_or("")
            .to_ascii_lowercase(),
        "identityfile",
        "the connect carries the dialog's own key, first: {:?}",
        target.command_line
    );
    assert_eq!(
        target.command_line[0].1, path,
        "byte for byte — every backslash, every letter with a mark, and the space"
    );
}

/// The **bookmark** is written through the store, and the sidebar is re-read so
/// it shows up.
#[test]
fn the_bookmark_is_written_through_the_store() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let bookmarks = dir.path().join("bookmarks.toml");
    let settings_path = dir.path().join("settings.toml");
    let config = dir.path().join("config");

    let mut app = an_app()
        .with_host_source(emuterra_ui::host_details_dialog::HostSource {
            ssh_config: config,
            bookmarks: bookmarks.clone(),
            settings_path: Some(settings_path),
            store: Arc::new(emuterra_secrets::MemoryStore::new()),
            agent: None,
            reveal_s: 30,
            clipboard_clear_s: 60,
            clock: Arc::new(emuterra_ui::host_details_dialog::TestClock::new()),
        })
        .on_open_session(|_target, _bridge| Err("this test opens no session".to_string()));

    app.open_connect_dialog();
    for c in "web-1".chars() {
        assert!(
            app.press(typed(c)).is_none(),
            "a character went to the field"
        );
    }
    // Down to the **save as bookmark** switch and turn it on. There are eight
    // stops above it — host, port, user, password, auth mode, identity file, its
    // Browse… button, the advanced expander — and the number is written out rather
    // than counted by hand.
    for _ in 0..8 {
        assert!(app.press(named(NamedKey::ArrowDown)).is_none());
    }
    assert!(app.press(typed(' ')).is_none(), "space turns the switch on");
    assert!(
        app.modal_lines()
            .join("\n")
            .contains("Save as bookmark: true"),
        "the switch says it is on: {:?}",
        app.modal_lines()
    );

    assert!(
        app.press(named(NamedKey::Enter)).is_none(),
        "Enter is the page's key"
    );

    let store = emuterra_session::bookmarks::BookmarkStore::new(bookmarks);
    let all = store.load().expect("the store reads");
    assert_eq!(all.len(), 1, "one bookmark was written: {all:?}");
    assert_eq!(all[0].name, "web-1", "named after the host");
    assert_eq!(all[0].hostname, "web-1");
}

// ── the legacy algorithms ───────────────────────────────────────────────────

/// The design's "a Legacy toggle" writes the host's own answer down **and**
/// the connect reads it back: the session opens against a server that speaks
/// **nothing but** the weak algorithms.
///
/// ## Why the server is the proof
///
/// Because a test that only looked at the bookmark would prove that a field is
/// written, and not that the **connection** uses it. The fixture server here
/// offers `3des-cbc`, the SHA-1 key exchange and an `ssh-rsa` host key — and
/// **nothing else** — so a client with the modern set cannot talk to it at
/// all, and a client with the legacy set can. The connect that comes up is
/// therefore a connect that really used the legacy algorithms.
#[test]
fn legacy_on_writes_the_bookmark_and_connects_with_the_legacy_set() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let runtime = tokio::runtime::Runtime::new().expect("a runtime");

    // The **server** and the files, from the same fixture every other test in
    // this repository uses.
    let host_key = emuterra_sshcore::test_support::rsa_host_key();
    let client_key = emuterra_sshcore::test_support::ed25519_key();
    let listener = runtime
        .block_on(tokio::net::TcpListener::bind(("127.0.0.1", 0)))
        .expect("a listener");
    let port = listener.local_addr().expect("the address").port();
    let server = runtime.block_on(emuterra_sshcore::test_support::spawn(
        emuterra_sshcore::test_support::ServerOptions {
            // SHA-1 kex, `3des-cbc` and an `ssh-rsa` host key — **only** those.
            preferred: emuterra_sshcore::test_support::legacy_preferred_only_des(),
            host_key: host_key.clone(),
            authorized_keys: vec![client_key.public_key().clone()],
            greeting: Some("the legacy server\r\n".to_string()),
            ..Default::default()
        },
        listener,
    ));
    let files = emuterra_sshcore::test_support::write_fixture(
        dir.path(),
        port,
        "tester",
        &host_key,
        &client_key,
    )
    .expect("the fixture files are written");

    // The **dialog**: the legacy switch is on, and the session is saved as a
    // bookmark under the fixture's own alias.
    let bookmarks = dir.path().join("bookmarks.toml");
    let store = emuterra_session::bookmarks::BookmarkStore::new(bookmarks.clone());
    let request = connect_dialog::read(
        &values(&[
            (
                connect_dialog::HOST,
                emuterra_sshcore::test_support::FIXTURE_ALIAS,
            ),
            (connect_dialog::LEGACY, "true"),
            (connect_dialog::SAVE, "true"),
            (connect_dialog::BOOKMARK_NAME, ""),
            (connect_dialog::FOLDER, ""),
        ]),
        &Defaults::default(),
    )
    .expect("the values are good");
    assert!(request.legacy, "the switch was on");
    let saved = connect_dialog::save(&store, &request).expect("the bookmark is saved");

    // The **bytes** of the file: the host's own answer is written down, and it
    // is written down as `true`.
    let written = std::fs::read_to_string(&bookmarks).expect("the bookmarks file");
    assert!(
        written.contains("legacy_algorithms = true"),
        "the file says the host needs the weak algorithms: {written}"
    );

    // The **connect**: the product's own function, with the product's own
    // settings, against the server that speaks nothing else.
    let opened = emuterra_ui::connect::open_with_known_hosts(
        &ConnectTarget::named(saved.name.clone()),
        &files.session_config,
        &passwords(),
        &prompt_bridge(),
        emuterra_ui::connect::ConnectSettings {
            legacy: emuterra_core::connect::LegacySetting::Auto,
            legacy_per_host: true,
            bookmarks: Some(bookmarks.clone()),
            ..Default::default()
        },
    );
    assert!(
        opened.is_ok(),
        "the connect used the legacy set and the session came up: {:?}",
        opened.err()
    );
    assert_eq!(
        server.authentications(),
        1,
        "and the server authenticated the client: {:?}",
        server.authentications()
    );
}

/// The other half of the claim: with the switch **off**, the bookmark says
/// nothing about the weak algorithms and the connect does **not** use them —
/// which the same server proves, because it speaks nothing else.
#[test]
fn legacy_off_writes_nothing_about_it() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let runtime = tokio::runtime::Runtime::new().expect("a runtime");

    let host_key = emuterra_sshcore::test_support::rsa_host_key();
    let client_key = emuterra_sshcore::test_support::ed25519_key();
    let listener = runtime
        .block_on(tokio::net::TcpListener::bind(("127.0.0.1", 0)))
        .expect("a listener");
    let port = listener.local_addr().expect("the address").port();
    let _server = runtime.block_on(emuterra_sshcore::test_support::spawn(
        emuterra_sshcore::test_support::ServerOptions {
            preferred: emuterra_sshcore::test_support::legacy_preferred_only_des(),
            host_key: host_key.clone(),
            authorized_keys: vec![client_key.public_key().clone()],
            greeting: Some("the legacy server\r\n".to_string()),
            ..Default::default()
        },
        listener,
    ));
    let files = emuterra_sshcore::test_support::write_fixture(
        dir.path(),
        port,
        "tester",
        &host_key,
        &client_key,
    )
    .expect("the fixture files are written");

    let bookmarks = dir.path().join("bookmarks.toml");
    let store = emuterra_session::bookmarks::BookmarkStore::new(bookmarks.clone());
    let request = connect_dialog::read(
        &values(&[
            (
                connect_dialog::HOST,
                emuterra_sshcore::test_support::FIXTURE_ALIAS,
            ),
            (connect_dialog::LEGACY, "false"),
            (connect_dialog::SAVE, "true"),
            (connect_dialog::BOOKMARK_NAME, ""),
            (connect_dialog::FOLDER, ""),
        ]),
        &Defaults::default(),
    )
    .expect("the values are good");
    assert!(!request.legacy, "the switch was off");
    let saved = connect_dialog::save(&store, &request).expect("the bookmark is saved");

    let written = std::fs::read_to_string(&bookmarks).expect("the bookmarks file");
    assert!(
        !written.contains("legacy_algorithms = true"),
        "the file says nothing about the weak algorithms: {written}"
    );

    // The connect **fails**, and it fails because the server speaks nothing
    // but the weak algorithms: the modern set cannot talk to it.
    let opened = emuterra_ui::connect::open_with_known_hosts(
        &ConnectTarget::named(saved.name.clone()),
        &files.session_config,
        &passwords(),
        &prompt_bridge(),
        emuterra_ui::connect::ConnectSettings {
            legacy: emuterra_core::connect::LegacySetting::Auto,
            legacy_per_host: true,
            bookmarks: Some(bookmarks.clone()),
            ..Default::default()
        },
    );
    assert!(
        opened.is_err(),
        "the modern set cannot talk to a server that speaks nothing else: {:?}",
        opened.err()
    );
}

/// The password side of a connect, wired the way the product wires it.
///
/// A **`MemoryStore`**, because the OS keychain is a side effect on the
/// person's machine and a test must not have one. These hosts authenticate
/// with a key, so the password side is never asked.
fn passwords() -> emuterra_ui::connect::PasswordSetup {
    emuterra_ui::connect::PasswordSetup {
        store: Arc::new(emuterra_secrets::MemoryStore::new()),
        policy: emuterra_core::password::PasswordPolicy::Always,
        cache: Arc::new(emuterra_core::password::SessionCache::new(
            Duration::from_secs(900),
        )),
    }
}

/// The bridge a connect asks through. Nobody answers on it: these hosts are
/// known to the `known_hosts` file the fixture wrote, so no question is asked.
fn prompt_bridge() -> emuterra_ui::prompt::PromptBridge {
    emuterra_ui::prompt::prompt_channel().0
}

/// The **decision** the connect makes: the schema's switch, the schema's
/// permission and the host's own answer.
///
/// ## Why it is tested apart from the connect
///
/// Because the connect needs a server and a key exchange, and this is a
/// question about three values and a file. The connect that uses the answer is
/// proved by the two tests above.
#[test]
fn the_host_s_own_answer_is_what_the_connect_reads() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let bookmarks = dir.path().join("bookmarks.toml");
    let store = emuterra_session::bookmarks::BookmarkStore::new(bookmarks.clone());
    let mut request = a_request();
    request.bookmark_name = "web-1".to_string();
    request.legacy = true;
    connect_dialog::save(&store, &request).expect("the bookmark is saved");

    let auto = emuterra_core::connect::LegacySetting::Auto;

    assert!(
        emuterra_ui::connect::legacy_algorithms_for("web-1", auto, true, Some(&bookmarks)),
        "the host asked for the weak algorithms and the product lets it ask"
    );
    assert!(
        !emuterra_ui::connect::legacy_algorithms_for("db-1", auto, true, Some(&bookmarks)),
        "and a host that never asked does not get them"
    );
    assert!(
        !emuterra_ui::connect::legacy_algorithms_for("web-1", auto, false, Some(&bookmarks)),
        "the product does not let a host ask: `ssh.allow_legacy_algorithms_per_host` is off"
    );
    assert!(
        !emuterra_ui::connect::legacy_algorithms_for(
            "web-1",
            emuterra_core::connect::LegacySetting::Off,
            true,
            Some(&bookmarks)
        ),
        "the product's `off` is the product's"
    );
    assert!(
        emuterra_ui::connect::legacy_algorithms_for(
            "db-1",
            emuterra_core::connect::LegacySetting::Always,
            false,
            None
        ),
        "the product's `always` needs no file and no host's answer"
    );
    assert!(
        !emuterra_ui::connect::legacy_algorithms_for("web-1", auto, true, None),
        "and a connect with no bookmarks has no host that could ask"
    );
}

// ── The Identity file's Browse… ─────────────────────────

/// A picker that records what it was asked and answers what it was told.
struct BrowseFake {
    asked: Mutex<Vec<emuterra_ui::file_dialog::PickRequest>>,
    answer: Mutex<
        Option<Result<emuterra_ui::file_dialog::Pick, emuterra_ui::file_dialog::PickerError>>,
    >,
}

impl emuterra_ui::file_dialog::FilePicker for BrowseFake {
    fn pick_save(
        &self,
        _request: emuterra_ui::file_dialog::PickRequest,
    ) -> emuterra_ui::file_dialog::PickHandle {
        emuterra_ui::file_dialog::on_worker(|| Err(emuterra_ui::file_dialog::PickerError::NoPicker))
    }
    fn pick_open(
        &self,
        request: emuterra_ui::file_dialog::PickRequest,
    ) -> emuterra_ui::file_dialog::PickHandle {
        self.asked.lock().unwrap().push(request);
        let answer = self.answer.lock().unwrap().take().expect("one answer");
        emuterra_ui::file_dialog::on_worker(move || answer)
    }
}

/// The Identity file row's value, as the panel holds it.
fn identity_value(app: &TerminalApp) -> String {
    app.modal_rows()
        .iter()
        .find_map(|r| match r {
            emuterra_ui::modal::ModalRow::Input { key, field, .. }
                if key == connect_dialog::IDENTITY_FILE =>
            {
                Some(field.value().to_string())
            }
            _ => None,
        })
        .expect("the Identity file row")
}

/// The Identity file field has a **Browse…** that opens the OS dialog filtered
/// for key files and fills the row with the chosen path.
#[test]
fn the_identity_file_field_has_a_browse_button_that_fills_it() {
    let picked = std::path::PathBuf::from("/home/user/.ssh/id_ed25519");
    let picker = Arc::new(BrowseFake {
        asked: Mutex::new(Vec::new()),
        answer: Mutex::new(Some(Ok(emuterra_ui::file_dialog::Pick::Chosen(vec![
            picked.clone(),
        ])))),
    });
    let mut app = an_app().with_file_picker({
        let dyn_picker: Arc<dyn emuterra_ui::file_dialog::FilePicker> = picker.clone();
        dyn_picker
    });
    assert!(app.open_connect_dialog(), "the connect dialog opened");
    app.refresh_hits((1400, 900));

    // The Browse… button is there, beside the Identity file row.
    let ordinal = app
        .modal_buttons()
        .into_iter()
        .find(|(_, _, key)| key == connect_dialog::BROWSE)
        .expect("a Browse… button")
        .0;
    assert_eq!(
        app.modal_button_press(ordinal).as_deref(),
        Some(connect_dialog::BROWSE)
    );

    // The picker's answer is drained, and the row is filled with the path.
    let mut drained = false;
    for _ in 0..400 {
        if app.tick_file_pick() {
            drained = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(drained, "the picker never answered");
    assert_eq!(
        identity_value(&app),
        picked.display().to_string(),
        "the chosen key file fills the Identity file row"
    );

    // The dialog was asked with a filter for key files.
    let asked = picker.asked.lock().unwrap();
    assert_eq!(asked.len(), 1, "the Browse… asked the picker once");
    assert!(
        !asked[0].filters.is_empty(),
        "the dialog filters for key files: {:?}",
        asked[0]
    );
    assert!(
        asked[0].filters[0]
            .patterns
            .iter()
            .any(|p| p.contains("pem")),
        "the first filter names key files: {:?}",
        asked[0].filters
    );
}

/// An **edit that renames** a host renames that host — it does not leave the
/// old one beside a new one. And the edit keeps the key file and the jump
/// host the form shows, which the old write dropped.
#[test]
fn renaming_a_host_in_its_edit_form_renames_it_and_keeps_its_key_and_jump() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let store = emuterra_session::bookmarks::BookmarkStore::new(dir.path().join("bookmarks.toml"));
    store
        .upsert(emuterra_session::bookmarks::Bookmark {
            name: "old-name".to_string(),
            hostname: "192.0.2.10".to_string(),
            port: 22,
            user: "demo".to_string(),
            ..Default::default()
        })
        .expect("the host is saved");
    let mut request = a_request();
    request.bookmark_name = "new-name".to_string();
    request.host = "192.0.2.11".to_string();
    request.identity_file = "C:/keys/id_ed25519".to_string();
    request.proxy_jump = "bastion".to_string();

    connect_dialog::save_editing(&store, &request, "old-name").expect("the edit is saved");

    let all = store.load().expect("the file reads back");
    let names: Vec<&str> = all.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names, ["new-name"], "the rename left a second host behind");
    assert_eq!(all[0].hostname, "192.0.2.11");
    assert_eq!(all[0].identity_file.as_deref(), Some("C:/keys/id_ed25519"));
    assert_eq!(all[0].proxy_jump(), Some("bastion"));
}

// ── the sections and the disabled Connect  ───────────

/// The New session form is one plain list, in the order it is filled in: where to,
/// who, and how to sign in. What is optional comes last, in its expander.
#[test]
fn the_connect_form_is_one_list_with_the_advanced_options_last() {
    use emuterra_ui::modal::ModalRow;
    let modal = connect_dialog::modal(&Defaults::default());
    let keys: Vec<&str> = modal
        .rows
        .iter()
        .filter_map(|row| match row {
            ModalRow::Heading(title) => Some(title.as_str()),
            ModalRow::Input { key, .. }
            | ModalRow::Select { key, .. }
            | ModalRow::Expander { key, .. } => Some(key.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        keys,
        [
            connect_dialog::HOST,
            connect_dialog::PORT,
            connect_dialog::USER,
            connect_dialog::PASSWORD,
            connect_dialog::AUTH_MODE,
            connect_dialog::IDENTITY_FILE,
            connect_dialog::ADVANCED,
        ]
    );
}

/// Connect is disabled without a host and the foot says why; typing a host
/// enables it in the same frame.
#[test]
fn connect_is_disabled_without_a_host_and_the_foot_says_why() {
    use emuterra_ui::modal::ModalRow;
    let connect_enabled = |modal: &emuterra_ui::modal::Modal| -> bool {
        modal
            .rows
            .iter()
            .find_map(|row| match row {
                ModalRow::Buttons { buttons, .. } => buttons
                    .iter()
                    .find(|b| b.key == connect_dialog::CONNECT)
                    .map(|b| b.enabled),
                _ => None,
            })
            .expect("the Connect button")
    };
    let empty = connect_dialog::modal(&Defaults::default());
    assert!(!connect_enabled(&empty), "no host: Connect is disabled");
    assert_eq!(
        empty.footer_status.as_deref(),
        Some(
            emuterra_session::i18n::english_text("connect-dialog.host-empty")
                .expect("the host-empty sentence")
                .as_str()
        ),
        "the foot says which field is missing"
    );
    let filled = connect_dialog::modal_with(
        &Defaults::default(),
        &connect_dialog::Initial {
            host: "web-1".into(),
            ..Default::default()
        },
    );
    assert!(connect_enabled(&filled), "a host: Connect is enabled");
    assert_eq!(filled.footer_status, None, "nothing is missing");

    let mut app = an_app();
    assert!(app.open_connect_dialog());
    assert_eq!(
        app.modal_footer_status(),
        Some(
            emuterra_session::i18n::english_text("connect-dialog.host-empty")
                .expect("the host-empty sentence")
                .as_str()
        )
    );
    let enabled_in_app = |app: &TerminalApp| -> bool {
        app.modal_rows()
            .iter()
            .find_map(|row| match row {
                ModalRow::Buttons { buttons, .. } => buttons
                    .iter()
                    .find(|b| b.key == connect_dialog::CONNECT)
                    .map(|b| b.enabled),
                _ => None,
            })
            .expect("the Connect button")
    };
    assert!(!enabled_in_app(&app), "no host yet");
    assert!(app.press(typed('w')).is_none());
    assert_eq!(
        app.modal_footer_status(),
        None,
        "typing a host clears the note"
    );
    assert!(enabled_in_app(&app), "Connect is enabled in the same frame");
}

// ── the advanced expander ──────────────────────────────────────────────

/// The jump host and the legacy switch stand in **one expander** whose header says what
/// is set: closed and "Defaults" when nothing is, open and listing the values when
/// something is.
#[test]
fn the_advanced_options_are_one_expander_that_says_what_is_set() {
    use emuterra_ui::modal::ModalRow;
    let summary_of = |modal: &emuterra_ui::modal::Modal| {
        modal.rows.iter().find_map(|r| match r {
            ModalRow::Expander {
                key, summary, open, ..
            } if key == connect_dialog::ADVANCED => Some((summary.clone(), *open)),
            _ => None,
        })
    };
    let plain = connect_dialog::modal(&Defaults::default());
    assert_eq!(
        summary_of(&plain),
        Some(("Defaults".to_string(), false)),
        "nothing set: the header says defaults and the expander is closed"
    );
    let set = connect_dialog::modal_with(
        &Defaults::default(),
        &connect_dialog::Initial {
            proxy_jump: "relay.example".to_string(),
            legacy: Some(true),
            ..Default::default()
        },
    );
    assert_eq!(
        summary_of(&set),
        Some((
            "via relay.example \u{b7} legacy algorithms on".to_string(),
            true
        )),
        "set: the header lists the values and the expander is open"
    );
    assert!(
        set.rows
            .iter()
            .any(|r| matches!(r, ModalRow::Input { key, .. } if key == connect_dialog::PROXY_JUMP)),
        "an open expander's rows are live rows"
    );
}

/// A jump host typed and the legacy switch ticked in the expander survive the rebuild that
/// *Save as bookmark* causes, **with the expander closed** (the rebuild reads the
/// submission, which includes the closed expander's rows).
#[test]
fn the_advanced_values_survive_ticking_save_as_bookmark_with_the_expander_closed() {
    let mut app = an_app();
    app.open_connect_dialog();
    app.refresh_hits((1400, 900));
    // host, port, user, password, auth mode, identity file, Browse…, then the
    // expander: seven downs.
    for _ in 0..7 {
        assert!(app.press(named(NamedKey::ArrowDown)).is_none());
    }
    assert!(app.press(typed(' ')).is_none(), "space opens the expander");
    assert!(app.press(named(NamedKey::ArrowDown)).is_none());
    for c in "relay.example".chars() {
        assert!(app.press(typed(c)).is_none());
    }
    assert!(app.press(named(NamedKey::ArrowDown)).is_none());
    assert!(
        app.press(typed(' ')).is_none(),
        "space turns the legacy switch on"
    );
    // Back up to the header, close it, down to the save box and tick it.
    assert!(app.press(named(NamedKey::ArrowUp)).is_none());
    assert!(app.press(named(NamedKey::ArrowUp)).is_none());
    assert!(app.press(typed(' ')).is_none(), "space closes the expander");
    assert!(app.press(named(NamedKey::ArrowDown)).is_none());
    assert!(app.press(typed(' ')).is_none(), "space ticks the box");
    let text = app.modal_lines().join("\n");
    assert!(text.contains("Save as bookmark: true"), "{text}");
    assert!(
        text.contains("via relay.example \u{b7} legacy algorithms on"),
        "the closed expander's values survived the rebuild: {text}"
    );
}

/// An **edit** carries no sub-heading under the title and no
/// gap before the first section. The panel used to open with the *New session*
/// heading (the constructor drops it only when it equals the title, and an edit
/// is titled *Edit session*), so the body said *New session* under *Edit
/// session* with an empty band between it and the host.
#[test]
fn an_edit_has_no_new_session_heading_above_the_first_section() {
    use emuterra_ui::modal::{Modal, ModalRow};
    let initial = emuterra_ui::connect_dialog::Initial {
        host: "192.0.2.10".into(),
        port: "2222".into(),
        user: "deploy".into(),
        name: "web-1".into(),
        folder: "PROD".into(),
        save: true,
        editing: true,
        ..Default::default()
    };
    let modal: Modal = connect_dialog::modal_with(&Defaults::default(), &initial);
    let new_session = emuterra_session::tr!(connect_dialog::TITLE);
    assert!(
        !modal.rows.iter().any(|row| matches!(
            row,
            ModalRow::Heading(text) | ModalRow::Group(text) | ModalRow::Text(text)
                if text.trim().eq_ignore_ascii_case(new_session.trim())
        )),
        "the body says New session under Edit session: {:?}",
        modal.rows
    );
    // The first row of the body is the host, with nothing above it.
    assert!(
        matches!(
            modal.rows.first(),
            Some(ModalRow::Input { key, .. }) if key == connect_dialog::HOST
        ),
        "the body does not start at the host: {:?}",
        modal.rows.first()
    );
}
