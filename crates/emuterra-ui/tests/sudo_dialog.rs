//! The sudo password panel: its words, its *Remember* default, and the rule
//! that the typed value only leaves as a `Secret`.

use emuterra_ui::modal::ModalRow;
use emuterra_ui::prompt::PromptRequest;
use emuterra_ui::sudo_dialog::sudo_dialog;

fn request(remember_offered: bool, error: Option<&str>) -> PromptRequest {
    PromptRequest::SudoPassword {
        host: "web-1".into(),
        user: "deploy".into(),
        remember_offered,
        stored_where: "the system keychain".into(),
        last_error: error.map(str::to_string),
    }
}

#[test]
fn the_title_names_the_host_and_the_field_is_masked() {
    let modal = sudo_dialog(1, &request(true, None));
    assert_eq!(modal.title, "Password for sudo on web-1");
    let masked = modal.rows.iter().any(|row| match row {
        ModalRow::Input { field, .. } => field.display().chars().all(|c| c == '•' || c == '*'),
        _ => false,
    });
    assert!(masked, "an Input row holds the password");
}

#[test]
fn remember_is_offered_only_with_a_store_and_starts_off() {
    let with = sudo_dialog(1, &request(true, None));
    let choice = with.rows.iter().find_map(|row| match row {
        ModalRow::Choice { selected, .. } => Some(*selected),
        _ => None,
    });
    assert_eq!(choice, Some(false), "Remember starts off");
    let without = sudo_dialog(1, &request(false, None));
    assert!(!without
        .rows
        .iter()
        .any(|r| matches!(r, ModalRow::Choice { .. })));
}

#[test]
fn a_failed_attempt_comes_first() {
    let modal = sudo_dialog(1, &request(true, Some("sudo refused: nope")));
    assert!(matches!(modal.rows.first(), Some(ModalRow::InfoBar { .. })));
}

#[test]
fn only_use_sudo_answers_and_a_cancel_sends_no_password() {
    use emuterra_ui::modal::ModalResult;
    use emuterra_ui::prompt::{
        prompt_reply, PromptReply, CANCEL, CONNECT, PASSWORD_VALUE, REMEMBER_VALUE,
    };
    let values = vec![
        (PASSWORD_VALUE.to_string(), "typed-secret-value".to_string()),
        (REMEMBER_VALUE.to_string(), "true".to_string()),
    ];
    let request = request(true, None);
    match prompt_reply(
        &request,
        ModalResult::Chosen {
            button: CONNECT.to_string(),
            values: values.clone(),
        },
    ) {
        PromptReply::Password { password, remember } => {
            assert_eq!(password.expose(), "typed-secret-value");
            assert!(remember);
            assert!(!format!("{password:?}").contains("typed-secret-value"));
        }
        _ => panic!("the answer is a password"),
    }
    assert!(matches!(
        prompt_reply(
            &request,
            ModalResult::Chosen {
                button: CANCEL.to_string(),
                values
            }
        ),
        PromptReply::Cancelled
    ));
}
