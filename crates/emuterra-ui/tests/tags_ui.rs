use emuterra_ui::{
    field::{Field, FieldKey},
    modal::{Modal, ModalOutcome, ModalRow, Stop},
};

fn editor(tags: Vec<String>) -> Modal {
    Modal::new(
        "Host details",
        vec![ModalRow::Tags {
            key: "tags".into(),
            label: "Tags".into(),
            tags,
            input: Field::default(),
        }],
    )
}

fn tags(modal: &Modal) -> (&[String], String) {
    match &modal.rows[0] {
        ModalRow::Tags { tags, input, .. } => (tags, input.display()),
        _ => unreachable!(),
    }
}

#[test]
fn enter_and_comma_add_normalized_tags_and_empty_backspace_removes_last() {
    let mut modal = editor(vec![]);
    for c in "Prod".chars() {
        modal.key(FieldKey::Char(c));
    }
    assert_eq!(modal.key(FieldKey::Submit), ModalOutcome::Keep);
    assert_eq!(tags(&modal), (&["prod".to_string()][..], String::new()));
    for c in "eu,".chars() {
        modal.key(FieldKey::Char(c));
    }
    assert_eq!(tags(&modal).0, &["prod", "eu"]);
    modal.key(FieldKey::Backspace);
    assert_eq!(tags(&modal).0, &["prod"]);
}

#[test]
fn tab_reaches_each_chip_remove_control_and_delete_removes_focused_chip() {
    let mut modal = editor(vec!["prod".into(), "eu".into()]);
    assert_eq!(modal.current_stop(), Some(Stop::Row(0)));
    modal.key(FieldKey::Tab);
    assert_eq!(modal.current_stop(), Some(Stop::TagRemove(0, 0)));
    modal.key(FieldKey::Tab);
    assert_eq!(modal.current_stop(), Some(Stop::TagRemove(0, 1)));
    modal.key(FieldKey::Submit);
    assert_eq!(tags(&modal).0, &["prod"]);
}
