//! `PanelKind`: every panel maps to one of the eight kinds, the kinds carry the
//! minimum sizes of the per-kind table, and the dialog builders have the kind the
//! table lists them under.

use emuterra_ui::modal::{Modal, ModalButton, ModalPurpose, ModalRow, PanelKind};

fn buttons(n: usize) -> ModalRow {
    ModalRow::Buttons {
        buttons: (0..n)
            .map(|i| ModalButton::new(&format!("b{i}"), format!("B{i}")))
            .collect(),
        selected: 0,
    }
}

#[test]
fn every_purpose_maps_to_a_kind() {
    for purpose in ModalPurpose::ALL {
        let kind = Modal::new("t", vec![buttons(1)])
            .with_purpose(*purpose)
            .kind();
        assert!(PanelKind::ALL.contains(&kind), "{purpose:?} -> {kind:?}");
    }
}

#[test]
fn the_purposes_have_the_kinds_the_table_gives_them() {
    let table = [
        (ModalPurpose::Prompt(1), PanelKind::Prompt),
        (ModalPurpose::Editor, PanelKind::Editor),
        (ModalPurpose::Host, PanelKind::Editor),
        (ModalPurpose::TypedSshOffer, PanelKind::Confirm),
        (ModalPurpose::Manager, PanelKind::Manager),
        (ModalPurpose::Connect, PanelKind::Editor),
        (ModalPurpose::Rotate, PanelKind::Wizard),
        (ModalPurpose::Preset, PanelKind::SmallForm),
        (ModalPurpose::Parallel, PanelKind::Wizard),
        (ModalPurpose::Tunnels, PanelKind::Editor),
        (ModalPurpose::MoveToWindow, PanelKind::SmallForm),
        (ModalPurpose::CloseConfirm, PanelKind::Confirm),
        (ModalPurpose::Destructive, PanelKind::Confirm),
        (ModalPurpose::Updates, PanelKind::Wizard),
        (ModalPurpose::RemoteKeys, PanelKind::Manager),
    ];
    for (purpose, want) in table {
        let kind = Modal::new("t", vec![buttons(2)])
            .with_purpose(purpose)
            .kind();
        assert_eq!(kind, want, "{purpose:?}");
    }
}

/// `Info` is a Confirm when it asks (two or more buttons) and an Info when it
/// only informs.
#[test]
fn info_splits_by_button_count() {
    let info = Modal::new("t", vec![ModalRow::Text("x".into()), buttons(1)]);
    assert_eq!(info.kind(), PanelKind::Info);
    let confirm = Modal::new("t", vec![ModalRow::Text("x".into()), buttons(2)]);
    assert_eq!(confirm.kind(), PanelKind::Confirm);
    let none = Modal::new("t", vec![ModalRow::Text("x".into())]);
    assert_eq!(none.kind(), PanelKind::Info);
}

#[test]
fn the_palettes_are_palettes() {
    for name in [
        "command-palette-modal",
        "ai-palette-modal",
        "ai-palette-no-profile-modal",
    ] {
        let m = Modal::new("t", vec![buttons(1)]).with_help_kind(name);
        assert_eq!(m.kind(), PanelKind::Palette, "{name}");
    }
}

/// The table of minimum sizes and which kinds a person may resize.
#[test]
fn the_minimum_sizes_match_the_per_kind_table() {
    let table = [
        (PanelKind::Prompt, (480.0, 240.0), false),
        (PanelKind::Confirm, (420.0, 200.0), false),
        (PanelKind::SmallForm, (480.0, 260.0), false),
        (PanelKind::Editor, (760.0, 560.0), true),
        (PanelKind::Wizard, (760.0, 560.0), true),
        (PanelKind::Manager, (640.0, 480.0), true),
        (PanelKind::Info, (560.0, 420.0), true),
    ];
    for (kind, size, resizable) in table {
        assert_eq!(kind.min_size(), size, "{kind:?}");
        assert_eq!(kind.resizable(), resizable, "{kind:?}");
    }
    assert!(!PanelKind::Palette.resizable());
}

/// The panels that name themselves (`with_help_kind`) are placed by the table.
#[test]
fn the_named_panels_have_the_kinds_of_the_table() {
    let table: &[(&str, PanelKind)] = &[
        ("osc52-modal", PanelKind::Prompt),
        ("tree-menu-confirm-modal", PanelKind::Confirm),
        ("paste-dialog-modal", PanelKind::Confirm),
        ("clipboard-copy-limit-panel", PanelKind::Confirm),
        ("file-ops-dialog-delete-panel", PanelKind::Confirm),
        ("files-transfer-conflict", PanelKind::Confirm),
        ("edit-files-ask", PanelKind::Confirm),
        ("edit-files-edit-conflict", PanelKind::Confirm),
        ("drop-upload-folder-modal", PanelKind::Confirm),
        ("file-ops-dialog-rename-panel", PanelKind::SmallForm),
        ("file-ops-dialog-new-folder-panel", PanelKind::SmallForm),
        ("file-ops-dialog-new-file-panel", PanelKind::SmallForm),
        ("file-ops-dialog-chmod-panel", PanelKind::SmallForm),
        ("keygen-dialog-modal", PanelKind::SmallForm),
        ("tree-menu-name-modal-with-choices", PanelKind::SmallForm),
        ("modals-macros-open-macro-name-dialog", PanelKind::SmallForm),
        ("modals-macros-open-macro-export", PanelKind::SmallForm),
        ("syntax-editor-panel", PanelKind::Editor),
        ("macro-steps-modal", PanelKind::Editor),
        ("ai-panel-edit-modal", PanelKind::SmallForm),
        ("modals-macros-open-macro-edit", PanelKind::SmallForm),
        ("sync-dialog", PanelKind::Wizard),
        ("shell-integration-dialog-modal", PanelKind::Wizard),
        ("host-picker-modal", PanelKind::Manager),
        ("mcp-activity-modal", PanelKind::Manager),
        ("ai-panel-modal", PanelKind::SmallForm),
        ("crash-panel", PanelKind::Info),
        ("pages-show-licences", PanelKind::Info),
        ("diff-view-diff-panel", PanelKind::Info),
    ];
    for (name, want) in table {
        let m = Modal::new("t", vec![buttons(2)]).with_help_kind(name);
        assert_eq!(m.kind(), *want, "{name}");
    }
}
