//! The **risky dialogs** and the popup rules of the window.
//!
//! ## What is claimed here
//!
//! Three rules, each of them a rule the window
//! has to keep, checked over the dialogs the round's brief names:
//!
//! * **no `&` marker in a Serbian dialog** — the catalogue's `&` marks a
//!   menu's mnemonic, and a dialog is not a menu: a marker drawn as text is a
//!   character nobody wrote;
//! * **Cancel first, the primary last** — the safe answer is the first
//!   button under the pointer and the action the panel exists for is the
//!   rightmost one;
//! * **no scroll at 1169 × 635** — a small window, in the language whose
//!   sentences are the longer ones.
//!
//! ## Why this file is in the **language** group
//!
//! Because it **installs** the Serbian catalogue to read the sentences
//! through it, and the installed translator is one process-wide value
//! (see `tests/support/language.rs`).

use emuterra_session::i18n::Translator;
use emuterra_ui::chrome::{layout, ChromeConfig, Measurer};
use emuterra_ui::modal::{button_paint_order, Modal, ModalButton, ModalRow};
use emuterra_ui::prompt::PromptRequest;

/// The small window — the size the popup rule names.
const OWNER: (u32, u32) = (1169, 635);

/// A fingerprint of the **new** key, and one of the **recorded** key.
const OLD_SHA: &str = "SHA256:T3xBrJ5oAmJuYicmG+i+nb2bm7zj0k2G+rIBqqj54lo";
const NEW_SHA: &str = "SHA256:z0YqUXu08RdobYgHdq+egXgFL3RDQi7lJCT/B+YUqrg";

/// The **unknown**-key question.
fn unknown_request() -> PromptRequest {
    PromptRequest::HostKeyUnknown {
        host: "192.0.2.10".into(),
        port: 2222,
        algorithm: "ssh-ed25519".into(),
        sha256: NEW_SHA.into(),
        md5: "6d:92:69:10:29:e0:c8:17:96:30:47:5e:ca:1f:5f:3e".into(),
        hex: "11 22 33 44 55 66 77 88 99 aa bb cc dd ee ff 00".into(),
        bits: Some(256),
        strict: "ask".into(),
        can_store: true,
    }
}

/// The **changed**-key question.
fn changed_request() -> PromptRequest {
    PromptRequest::HostKeyChanged {
        host: "192.0.2.10".into(),
        port: 2222,
        algorithm: "ssh-ed25519".into(),
        new_sha256: NEW_SHA.into(),
        new_md5: "6d:92:69:10:29:e0:c8:17:96:30:47:5e:ca:1f:5f:3e".into(),
        new_hex: "11 22 33 44 55 66 77 88 99 aa bb cc dd ee ff 00".into(),
        new_bits: Some(256),
        old_sha256: OLD_SHA.into(),
        old_md5: "aa:bb:cc:dd:ee:ff:00:11:22:33:44:55:66:77:88:99".into(),
        old_hex: "00 11 22 33 44 55 66 77 88 99 aa bb cc dd ee ff".into(),
        old_bits: Some(256),
        file: "C:/Users/tester/.ssh/known_hosts".into(),
        line: 12,
        connect_anyway_allowed: true,
        strict: "no".into(),
    }
}

/// The **password** question.
fn password_request() -> PromptRequest {
    PromptRequest::Password {
        host: "192.0.2.10".into(),
        port: 2222,
        user: "demo".into(),
        attempts_left: 3,
        remember_offered: true,
        remember_default: false,
        stored_where: "the keychain".into(),
        last_error: None,
        host_key_just_accepted: false,
    }
}

/// The **passphrase** question.
fn passphrase_request() -> PromptRequest {
    PromptRequest::Passphrase {
        path: "C:/Users/tester/.ssh/id_ed25519".into(),
        fingerprint: NEW_SHA.into(),
        attempts_left: 3,
        remember_offered: true,
        remember_default: false,
        stored_where: "the keychain".into(),
        last_error: None,
    }
}

/// The **vault** question.
fn vault_request() -> PromptRequest {
    PromptRequest::VaultUnlock {
        path: "C:/Users/tester/.config/emuterra/vault.dat".into(),
        create: false,
        last_error: None,
        reason: Some("To save the password for demo@192.0.2.10.".into()),
    }
}

/// The **risky dialogs**, with the name each one is known by.
///
/// The list is the round's brief: the session form, the tunnel form, the
/// parallel run, the two host-key questions, the vault, the passphrase and the
/// password.
fn the_risky_dialogs() -> Vec<(&'static str, Modal)> {
    vec![
        (
            "the session form",
            emuterra_ui::connect_dialog::modal(&Default::default()),
        ),
        (
            "the tunnel form",
            emuterra_ui::tunnel_form::TunnelForm::new("127.0.0.1").modal(),
        ),
        (
            "the parallel run",
            emuterra_ui::parallel_dialog::ParallelDialog::new(
                emuterra_ui::parallel_panel::ParallelForm::from_settings(
                    &emuterra_session::Settings::default(),
                ),
                emuterra_parallel::Hosts::new(Vec::new(), 8),
            )
            .modal(),
        ),
        (
            "the unknown host key",
            emuterra_ui::host_key_dialog::unknown_dialog(2, &unknown_request()),
        ),
        (
            "the changed host key",
            emuterra_ui::host_key_dialog::changed_dialog(2, &changed_request()),
        ),
        (
            "the vault",
            emuterra_ui::vault_dialog::vault_dialog(2, &vault_request()),
        ),
        (
            "the passphrase",
            emuterra_ui::passphrase_dialog::passphrase_dialog(2, &passphrase_request()),
        ),
        (
            "the password",
            emuterra_ui::password_dialog::password_dialog(2, &password_request()),
        ),
    ]
}

/// The **foot**'s buttons of a dialog — the last row of buttons, which is the
/// panel's foot.
fn the_foot(modal: &Modal) -> Option<Vec<ModalButton>> {
    modal.rows.iter().rev().find_map(|row| match row {
        ModalRow::Buttons { buttons, .. } => Some(buttons.clone()),
        _ => None,
    })
}

/// The face and the chrome's own configuration.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// Every **visible** sentence of a dialog: its title, its headings, its texts,
/// its labels, its links and its buttons' labels.
fn the_visible_texts(modal: &Modal) -> Vec<String> {
    let mut texts = vec![modal.title.clone()];
    for row in &modal.rows {
        match row {
            ModalRow::Heading(text) | ModalRow::Text(text) | ModalRow::Status { text, .. } => {
                texts.push(text.clone());
            }
            ModalRow::Input { label, .. } | ModalRow::Select { label, .. } => {
                texts.push(label.clone());
            }
            ModalRow::Link { label, .. } => texts.push(label.clone()),
            ModalRow::Buttons { buttons, .. } => {
                for button in buttons {
                    texts.push(button.label.clone());
                }
            }
            _ => {}
        }
    }
    texts
}

/// **No Serbian dialog shows a menu's `&` marker.**
///
/// The catalogue marks a **menu** item's mnemonic with `&`, and the
/// window understands the marker in the menu bar and in the context menus. A
/// **dialog** is neither: the marker has no letter to underline there, so it
/// would be drawn as a character nobody wrote.
#[test]
fn no_serbian_dialog_shows_an_ampersand() {
    let _language = super::language::hold();
    let _serbian = _language.install(Translator::for_language("sr-Latn"));
    // The guard: the sentences are the Serbian catalogue's own.
    assert_eq!(
        emuterra_session::tr!("button-cancel"),
        "Otkaži",
        "the Serbian catalogue is installed"
    );

    for (name, modal) in the_risky_dialogs() {
        for text in the_visible_texts(&modal) {
            assert!(
                !text.contains('&'),
                "{name} shows a menu marker in a dialog: {text:?}"
            );
        }
    }
}

/// **The same sentence everywhere** — the local-shell action.
///
/// There is **one catalogue** (`assets/i18n/<language>.ftl`). Two keys for one
/// thing are fine; two **sentences** for one thing are not: the Serbian
/// window said *Nova lokalna shell sesija* on the tab row — an English word
/// inside a Serbian sentence.
///
/// The check is the two values being **equal**, so a fork cannot come back
/// through either key.
#[test]
fn the_local_shell_action_says_one_thing() {
    let _language = super::language::hold();
    let _serbian = _language.install(Translator::for_language("sr-Latn"));
    assert_eq!(
        emuterra_session::tr!("tab.new-local-shell"),
        emuterra_session::tr!("local-shell.new"),
        "the tab row's action says the one sentence"
    );
    assert!(
        !emuterra_session::tr!("tab.new-local-shell").contains("shell"),
        "the Serbian sentence carries no English word: {:?}",
        emuterra_session::tr!("tab.new-local-shell")
    );
}

/// **A Serbian dialog really speaks Serbian** — the labels are the Serbian
/// sentences and not the English ones.
///
/// The rule is worth its own test because a window can be *in* Serbian and
/// still draw an English dialog: the labels are read when the **panel is
/// built**, and a panel built before the catalogue was installed speaks the
/// language that was installed then.
#[test]
fn a_serbian_dialog_speaks_serbian() {
    let _language = super::language::hold();
    let _serbian = _language.install(Translator::for_language("sr-Latn"));
    let modal = emuterra_ui::connect_dialog::modal(&Default::default());
    let texts = the_visible_texts(&modal);
    assert!(
        texts.iter().any(|text| text == "Korisnik"),
        "the session form's user label is the Serbian sentence: {texts:?}"
    );
    assert!(
        !texts.iter().any(|text| text == "User"),
        "the session form still draws the English label: {texts:?}"
    );
}

/// **The primary is the first button of the foot, and the refusal is not it.**
///
/// ## Why the rule changed
///
/// The rule used to be the macOS one — the refusal first, the action last — and the unified design
/// system asks for the **Windows** order: the action **first**. Microsoft's own guideline puts the
/// action first
/// ([Microsoft](https://learn.microsoft.com/en-us/previous-versions/windows/desktop/bb246415(v=vs.85)),
/// [NN/g](https://www.nngroup.com/articles/ok-cancel-or-cancel-ok/)).
///
/// The **refusal** is still in the foot — a dialog without a way out is a
/// dialog a person has to close with the mouse — and it is still a
/// **secondary** button, never the primary.
#[test]
fn the_risky_dialogs_put_the_primary_first() {
    let _language = super::language::hold();
    let _serbian = _language.install(Translator::for_language("sr-Latn"));

    for (name, modal) in the_risky_dialogs() {
        let Some(buttons) = the_foot(&modal) else {
            continue;
        };
        let order = button_paint_order(&buttons);
        let painted: Vec<&ModalButton> = order.iter().map(|index| &buttons[*index]).collect();

        // The **first** button is the action the panel exists for.
        let primary = painted
            .iter()
            .position(|button| button.role == emuterra_ui::modal::ButtonRole::Primary);
        if let Some(primary) = primary {
            assert_eq!(
                primary, 0,
                "{name} does not put its primary answer first: {painted:?}"
            );
        }
        // And the **refusal** is in the foot and is **not** the primary.
        //
        // The refusal is found by its **key** and not by its label: the buttons'
        // keys are the window's own, and a refusal is called `cancel`, `close` or `tunnel-form.cancel` in the Serbian catalogue's own
        // words.
        let refusal = painted
            .iter()
            .find(|button| button.key.contains("cancel") || button.key.contains("close"));
        assert!(
            refusal.is_some(),
            "{name} has no way out in its foot: {painted:?}"
        );
        if let Some(refusal) = refusal {
            assert_ne!(
                refusal.role,
                emuterra_ui::modal::ButtonRole::Primary,
                "{name} makes its refusal the primary action: {painted:?}"
            );
        }
    }
}

/// **No risky dialog scrolls in a small window, in Serbian.**
///
/// The rule: at 1169 × 635 a
/// panel shows its whole body. Serbian is the language that decides whether it
/// is true, because every sentence is longer.
#[test]
fn the_risky_dialogs_fit_a_small_window_in_serbian() {
    let _language = super::language::hold();
    let _serbian = _language.install(Translator::for_language("sr-Latn"));

    let cfg = ChromeConfig::from_settings(&emuterra_session::Settings::default());
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    let l = layout(OWNER, &cfg);
    for (name, modal) in the_risky_dialogs() {
        let geo =
            emuterra_ui::chrome::modal_geometry(&l, &cfg, &m, &modal.title, &modal.rows, 0, None);
        // **Every** row of the body is on the screen — the claim itself, and
        // not the note's absence (a panel that scrolls no longer says so, so
        // the absence of the note would prove nothing).
        // The **body** of the panel: every row but its foot (which stands
        // below the body and never scrolls) and the *pin* marker (which is
        // not a row at all).
        let rows = modal
            .rows
            .iter()
            .filter(|row| !matches!(row, ModalRow::Pin))
            .count()
            - 1;
        assert_eq!(
            geo.visible, rows,
            "{name} scrolls at {OWNER:?}: {} of its {rows} body rows are drawn",
            geo.visible
        );
        assert!(
            geo.foot_note.is_none(),
            "{name} says where it is at {OWNER:?}: {:?}",
            geo.foot_note
        );
    }
}
