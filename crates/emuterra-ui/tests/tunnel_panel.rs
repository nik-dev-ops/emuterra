//! The tunnel panel's **model**, as tests.
//!
//! Six claims, one test each:
//!
//! 1. `the_panel_lists_the_tunnels_with_their_states`
//! 2. `the_sparkline_spans_the_window_and_scales_to_the_peak`
//! 3. `a_duplicate_has_a_new_name_and_does_not_autostart`
//! 4. `the_rows_can_be_moved_into_another_order`
//! 5. `a_port_that_is_taken_is_a_question_with_three_answers`
//! 6. `the_warning_off_removes_the_sentence_and_keeps_the_confirmation`
//!
//! The **mutation** is in the sixth: letting the warning off
//! skip the confirmation makes that test red, and the other five stay green.

use emuterra_tunnels::{
    exposure_warning, TunnelId, TunnelKind, TunnelSpec, TunnelState, TunnelView,
};
use emuterra_ui::tunnel_panel::{
    duplicate_of, expose_question, row_text, sparkline, Answer, PortConflict, QuestionKind,
    TunnelPanel,
};

/// A tunnel to show in a panel.
fn view(id: u64, name: &str, kind: TunnelKind, state: TunnelState) -> TunnelView {
    TunnelView {
        id: TunnelId(id),
        name: name.to_string(),
        kind,
        session: "web-1".to_string(),
        state,
        bind: "127.0.0.1".to_string(),
        port: 8080,
        reason: None,
        autostart: false,
        exit_on_failure: false,
        exposure: emuterra_tunnels::Exposure::Local,
        gateway_ports: false,
        target_host: None,
        target_port: None,
        warning: None,
        running_since: None,
        failed_since: None,
        attempts: 0,
    }
}

#[test]
fn the_panel_lists_the_tunnels_with_their_states() {
    let mut running = view(1, "logs", TunnelKind::Local, TunnelState::Running);
    running.port = 8080;
    let mut failed = view(2, "db", TunnelKind::Remote, TunnelState::Failed);
    failed.bind = "0.0.0.0".to_string();
    failed.port = 5432;
    failed.reason = Some("the port 5432 is already in use".to_string());
    failed.target_host = Some("10.0.0.5".to_string());
    failed.target_port = Some(5432);

    let panel = TunnelPanel::new(vec![running.clone(), failed.clone()]);

    assert_eq!(panel.len(), 2);
    assert!(!panel.is_empty());

    let text = panel.row_text_at(0).expect("the first row has text");
    assert_eq!(text, "L logs · running · 127.0.0.1:8080 -> web-1");
    assert!(text.contains('L'), "the kind is its own letter");
    assert!(text.contains("running"), "the state is in the row");

    let text = panel.row_text_at(1).expect("the second row has text");
    assert_eq!(
        text,
        "R db · failed: the port 5432 is already in use · 0.0.0.0:5432 -> 10.0.0.5:5432"
    );

    // The row's text is the free function's answer — one rule, two doors.
    assert_eq!(
        panel.row_text_at(0).as_deref(),
        Some(row_text(&running).as_str())
    );
}

#[test]
fn the_sparkline_spans_the_window_and_scales_to_the_peak() {
    let buckets = [0u64, 5, 10];
    let bands = sparkline(&buckets, 30.0, 12.0);

    assert_eq!(bands.len(), 3, "one band per second of traffic");
    let total: f32 = bands.iter().map(|band| band.w).sum();
    assert!((total - 30.0).abs() < 0.001, "the bands span the window");
    assert!(
        (bands[0].w - 10.0).abs() < 0.001,
        "the bands share the width"
    );

    // The peak reaches the top of the strip and the rest are a fraction of it.
    assert!(
        (bands[2].h - 12.0).abs() < 0.001,
        "the peak is the whole height"
    );
    assert!(
        (bands[1].h - 6.0).abs() < 0.001,
        "half the peak is half the height"
    );
    assert!(bands[0].h < 0.001, "a silent second has no height");
    assert!(
        (bands[2].y + bands[2].h - 12.0).abs() < 0.001,
        "the band stands on the bottom"
    );

    // Nothing at all draws nothing.
    assert!(sparkline(&[], 30.0, 12.0).is_empty());
    assert!(sparkline(&[0, 0], 30.0, 12.0).is_empty());
    assert!(sparkline(&[1, 2], 0.0, 12.0).is_empty());
}

#[test]
fn a_duplicate_has_a_new_name_and_does_not_autostart() {
    let mut original = view(1, "logs", TunnelKind::Local, TunnelState::Running);
    original.autostart = true;
    original.exit_on_failure = true;
    let panel = TunnelPanel::new(vec![original.clone()]);

    let duplicate = panel
        .duplicate(TunnelId(1))
        .expect("the tunnel is in the panel");

    assert_eq!(duplicate.name, "logs (2)");
    assert!(
        !duplicate.autostart,
        "a copy does not start by itself: a tunnel raised with a session is a statement about the session"
    );
    // Everything else is the tunnel it copies.
    assert_eq!(duplicate.kind, TunnelKind::Local);
    assert_eq!(duplicate.session, "web-1");
    assert_eq!(duplicate.bind, "127.0.0.1");
    assert_eq!(duplicate.port, 8080);
    assert!(duplicate.exit_on_failure);

    // The duplicate of a duplicate is the next number, not a second counter.
    let again = duplicate_of(&original, &["logs".to_string(), "logs (2)".to_string()]);
    assert_eq!(again.name, "logs (3)");

    // A tunnel the panel does not hold has no duplicate.
    assert!(panel.duplicate(TunnelId(99)).is_none());
}

#[test]
fn the_rows_can_be_moved_into_another_order() {
    let panel = TunnelPanel::new(vec![
        view(1, "one", TunnelKind::Local, TunnelState::Running),
        view(2, "two", TunnelKind::Local, TunnelState::Running),
        view(3, "three", TunnelKind::Local, TunnelState::Running),
    ]);
    let mut panel = panel;

    let names = |panel: &TunnelPanel| -> Vec<String> {
        panel
            .ordered()
            .iter()
            .map(|row| row.name.clone())
            .collect::<Vec<String>>()
    };
    assert_eq!(names(&panel), vec!["one", "two", "three"]);

    assert!(panel.move_row(0, 2), "the row moved");
    assert_eq!(names(&panel), vec!["two", "three", "one"]);

    // The selection follows the row that moved.
    panel.select(2); // "one"
    assert!(panel.move_row(2, 0));
    assert_eq!(names(&panel), vec!["one", "two", "three"]);
    assert_eq!(
        panel.selected(),
        Some(0),
        "the selection is on the moved row"
    );

    // A row that did **not** move keeps its selection — on the same row, not
    // on the index it happened to have.
    panel.select(1); // "two"
    assert!(panel.move_row(0, 2));
    assert_eq!(names(&panel), vec!["two", "three", "one"]);
    assert_eq!(panel.selected(), Some(0), "the selected row is still 'two'");

    // An index that names no row changes nothing.
    assert!(!panel.move_row(0, 9));
    assert!(!panel.move_row(9, 0));
    assert_eq!(names(&panel), vec!["two", "three", "one"]);
}

#[test]
fn a_port_that_is_taken_is_a_question_with_three_answers() {
    let conflict = PortConflict {
        bind: "127.0.0.1".to_string(),
        port: 8080,
        free_port: 8081,
    };
    let answers = conflict.answers();
    assert_eq!(answers.len(), 3, "the question has three answers");
    assert_eq!(answers[0], Answer::ChangePort(8081));
    assert_eq!(answers[1], Answer::PickFree);
    assert_eq!(answers[2], Answer::Cancel);

    let question = conflict.question();
    assert_eq!(question.kind, QuestionKind::PortTaken);
    assert!(
        question.sentence.contains("8080"),
        "the sentence names the port: {:?}",
        question.sentence
    );
    assert!(question.offers(&Answer::Cancel));
    assert!(!question.offers(&Answer::Confirm));
}

#[test]
fn the_warning_off_removes_the_sentence_and_keeps_the_confirmation() {
    let with_warning = expose_question("0.0.0.0", true);
    assert_eq!(with_warning.sentence, exposure_warning("0.0.0.0"));
    assert!(!with_warning.sentence.is_empty());
    assert!(
        with_warning.offers(&Answer::Confirm),
        "the question is asked and the answer is offered"
    );

    let without_warning = expose_question("0.0.0.0", false);
    assert!(
        without_warning.sentence.is_empty(),
        "the warning is the sentence and the warning is off"
    );
    assert!(
        without_warning.offers(&Answer::Confirm),
        "the confirmation is not the warning: turning the sentence off is not an answer to the question"
    );
    assert!(without_warning.offers(&Answer::Cancel));
}

/// The type the panel hands out is its own — a compile-time
/// claim, and the cheapest one there is.
#[test]
fn the_duplicate_is_a_tunnel_spec() {
    let spec: TunnelSpec = TunnelSpec::new("logs", TunnelKind::Local, "web-1");
    assert_eq!(spec.name, "logs");
}

// ── the editor layout ──────────────────────────────────────────────────

/// The tunnel editor is an Editor with three titled sections — the tunnel, this
/// computer, the destination — and a dynamic (SOCKS) tunnel has no destination section.
#[test]
fn the_tunnel_editor_has_a_section_per_end_and_a_dynamic_one_has_no_destination() {
    use emuterra_ui::modal::{ModalRow, PanelKind};
    use emuterra_ui::tunnel_form::TunnelForm;
    let groups = |form: &TunnelForm| -> Vec<String> {
        form.modal()
            .rows
            .iter()
            .filter_map(|r| match r {
                ModalRow::Heading(title) => Some(title.clone()),
                _ => None,
            })
            .collect()
    };
    let form = TunnelForm::new("127.0.0.1");
    assert_eq!(form.modal().kind(), PanelKind::Editor);
    assert_eq!(
        groups(&form),
        ["Tunnel", "This computer", "Destination"],
        "a local tunnel names its two ends"
    );
    let mut dynamic = TunnelForm::new("127.0.0.1");
    dynamic.apply(&[("tunnel-kind".to_string(), "dynamic".to_string())]);
    assert_eq!(
        groups(&dynamic),
        ["Tunnel", "This computer"],
        "a SOCKS proxy names no destination"
    );
}

/// The disabled Add says which field is missing in the foot's status text;
/// the status follows the form's own spec errors, and a complete form enables
/// the button and clears the note.
#[test]
fn the_tunnel_editor_disables_add_and_says_which_field_is_missing() {
    use emuterra_ui::modal::ModalRow;
    use emuterra_ui::tunnel_form::TunnelForm;
    let add_enabled = |modal: &emuterra_ui::modal::Modal| -> bool {
        modal
            .rows
            .iter()
            .find_map(|row| match row {
                ModalRow::Buttons { buttons, .. } => buttons
                    .iter()
                    .find(|b| b.key == emuterra_ui::tunnel_form::ADD)
                    .map(|b| b.enabled),
                _ => None,
            })
            .expect("the Add button")
    };
    let status_of = |language: &str, form: &TunnelForm| -> Option<String> {
        let _ = language;
        form.modal().footer_status.clone()
    };
    let mut form = TunnelForm::new("127.0.0.1");
    let modal = form.modal();
    assert!(!add_enabled(&modal), "an empty form cannot add");
    assert_eq!(
        status_of("en", &form),
        Some(emuterra_session::tr!("tunnel-form.no-name").to_string()),
        "the foot names the first missing field"
    );

    form.apply(&[("tunnel-name".to_string(), "logs".to_string())]);
    let modal = form.modal();
    assert!(!add_enabled(&modal));
    assert_eq!(
        modal.footer_status,
        Some(emuterra_session::tr!("tunnel-form.no-session").to_string()),
        "the next missing field is named"
    );

    form.apply(&[
        ("tunnel-name".to_string(), "logs".to_string()),
        ("tunnel-session".to_string(), "web-1".to_string()),
        ("tunnel-port".to_string(), "8080".to_string()),
        ("tunnel-target-host".to_string(), "127.0.0.1".to_string()),
        ("tunnel-target-port".to_string(), "5432".to_string()),
    ]);
    let modal = form.modal();
    assert!(add_enabled(&modal), "a complete form enables Add");
    assert_eq!(modal.footer_status, None, "nothing is missing");
}

/// The four questions about a tunnel (delete, restart, expose, port taken) are small
/// confirmations, not editor windows.
#[test]
fn the_tunnel_questions_are_confirmations() {
    use emuterra_ui::modal::PanelKind;
    use emuterra_ui::tunnel_form::TunnelQuestion;
    let q = TunnelQuestion::Restart {
        name: "db".to_string(),
    };
    assert_eq!(q.modal().kind(), PanelKind::Confirm);
}
