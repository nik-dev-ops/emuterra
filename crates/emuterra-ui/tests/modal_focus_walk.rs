//! Keyboard focus in every modal.
//!
//! `Tab` and `Shift`+`Tab` walk **every** control of a panel in visual order — each field,
//! check box, select, list, link, **each button** — then the close control, and wrap. The
//! focused control has the design system's focus ring. `Enter` activates it, `Space` toggles
//! a check box or follows a link, `Esc` cancels, and a key does nothing to a control that is
//! not focused. The host-key dialog used to alternate between Cancel and an invisible stop
//! and never reach "Trust and remember", "Connect once" or the X.

use emuterra_session::Settings;
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::field::{Field, FieldKey};
use emuterra_ui::modal::{
    ListItem, Modal, ModalButton, ModalOutcome, ModalRow, SelectOption, Stop,
};
use emuterra_ui::prompt::{prompt_modal_with, PromptRequest};

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn a_state<'a>(
    title: &'a str,
    rows: &'a [ModalRow],
    focus: Option<usize>,
    close_focused: bool,
) -> emuterra_ui::chrome::ChromeState<'a> {
    use emuterra_ui::chrome::{ChromeState, ModalPanel, SideTab, StatusStrip};
    ChromeState {
        // The **Hosts page** and the **Keybindings page**: no page is
        // showing in a state that is built by hand.
        hosts_page: None,
        keybindings_page: None,
        help_page: None,
        diagnostics_page: None,
        commands_page: None,
        form_page: None,
        notices: &[],
        alt_held: false,
        tree_has_keyboard: false,
        focused_tab: None,
        focused_side_tab: None,
        sftp: None,
        tunnels: None,
        macros: None,
        dividers: &[],
        pane_bands: &[],
        menu_bar: None,
        tooltip: None,
        menu: &[],
        toolbar: &[],
        tabs: &[],

        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree: &[],
        uncollapsed: &[],
        sessions_empty: None,
        selected_row: None,
        status: StatusStrip::default(),
        sidebar_search: None,
        side_tab: SideTab::Sessions,
        overlay: &[],
        context: None,
        hovered: None,
        pressed: None,
        scrollbar: emuterra_ui::chrome::Scrollbar::default(),
        home: None,
        search: None,
        modal: Some(ModalPanel {
            help_visible: true,
            origin: None,
            title,
            rows,
            scroll: 0,
            icon: emuterra_ui::icons::IconId("help"),
            focus,
            close_focused,
            select_popup: None,
        }),
        tab_scroll: 0,
        tiles: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
    }
}

/// Rings drawn in a panel: rectangles with the focus ring's width and the accent border.
fn rings(modal: &Modal, focus: Option<usize>, close_focused: bool) -> usize {
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let l = emuterra_ui::chrome::layout((1200, 900), &cfg);
    let (title, rows) = modal.title_and_rows();
    let state = a_state(title, rows, focus, close_focused);
    let map = emuterra_ui::chrome::hit_map(&a_font(), &l, &cfg, &state, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let painted = emuterra_ui::chrome::paint(&a_font(), &mut no_icons, &l, &cfg, &state, &map);
    painted
        .rects
        .iter()
        .filter(|r| r.border_color == cfg.accent && r.border >= cfg.focus_ring.width_px)
        .count()
}

/// Walks the panel with `Tab` and checks every stop: reached exactly once, a ring drawn on
/// it, the close control last, and the circle closed in both directions.
fn walk(name: &str, mut modal: Modal) {
    // The focus walk is the inventory of popup fields. Exercise both selection
    // doors for every input it encounters so a new dialog cannot skip coverage.
    for row in 0..modal.rows.len() {
        if !matches!(
            modal.rows[row],
            ModalRow::Input { .. } | ModalRow::Tags { .. }
        ) {
            continue;
        }
        let mut field_modal = modal.clone();
        match &mut field_modal.rows[row] {
            ModalRow::Input { field, .. } => field.set_text("alpha beta"),
            ModalRow::Tags { input, .. } => input.set_text("alpha beta"),
            _ => unreachable!(),
        }
        assert!(
            field_modal.focus_row(row, Some(0)),
            "{name}: input row {row} focuses"
        );
        assert_eq!(
            field_modal.key(FieldKey::SelectAll),
            ModalOutcome::Keep,
            "{name}: input row {row} keeps after Ctrl+A"
        );
        let field = match &field_modal.rows[row] {
            ModalRow::Input { field, .. } => field,
            ModalRow::Tags { input, .. } => input,
            _ => unreachable!(),
        };
        assert_eq!(
            field.selection(),
            Some((0, 10)),
            "{name}: input row {row} selects its full value"
        );

        let now = std::time::Instant::now();
        assert!(field_modal.field_pointer_press(
            row,
            1,
            0.0,
            now,
            std::time::Duration::from_millis(400)
        ));
        assert!(field_modal.field_pointer_drag(row, 4));
        let field = match &field_modal.rows[row] {
            ModalRow::Input { field, .. } => field,
            ModalRow::Tags { input, .. } => input,
            _ => unreachable!(),
        };
        assert_eq!(
            field.selected_text().as_deref(),
            Some("lph"),
            "{name}: input row {row} selects the dragged range"
        );
    }

    let stops = modal.stops();
    assert!(!stops.is_empty(), "{name}: no stop at all");
    assert_eq!(
        stops.last(),
        Some(&Stop::Close),
        "{name}: the X is the last stop"
    );
    let baseline = rings(&modal, None, false);
    // Start from the first stop, whatever the panel opened on.
    while modal.current_stop() != Some(stops[0]) {
        modal.key(FieldKey::Tab);
    }
    let mut seen = Vec::new();
    for _ in 0..stops.len() {
        let stop = modal
            .current_stop()
            .unwrap_or_else(|| panic!("{name}: on no stop"));
        seen.push(stop);
        let focus = (!modal.close_focused()).then_some(modal.focus);
        assert!(
            rings(&modal, focus, modal.close_focused()) > baseline,
            "{name}: no focus ring is drawn at {stop:?} (baseline {baseline} rings)"
        );
        assert_eq!(
            modal.key(FieldKey::Tab),
            ModalOutcome::Keep,
            "{name}: Tab keeps"
        );
    }
    assert_eq!(
        seen, stops,
        "{name}: Tab visited the stops out of order or skipped one"
    );
    assert_eq!(modal.current_stop(), Some(stops[0]), "{name}: Tab wraps");
    modal.key(FieldKey::BackTab);
    assert_eq!(
        modal.current_stop(),
        stops.last().copied(),
        "{name}: Shift+Tab wraps to the close control"
    );
    // On the X, only Enter and Space act; nothing else does anything.
    assert_eq!(modal.key(FieldKey::Char('x')), ModalOutcome::Keep, "{name}");
    assert_eq!(modal.key(FieldKey::Left), ModalOutcome::Keep, "{name}");
    assert_eq!(modal.current_stop(), stops.last().copied(), "{name}");
    assert_eq!(
        modal.key(FieldKey::Submit),
        ModalOutcome::Close,
        "{name}: Enter on X"
    );
    assert_eq!(
        modal.key(FieldKey::Char(' ')),
        ModalOutcome::Close,
        "{name}: Space on X"
    );
    assert_eq!(
        modal.key(FieldKey::Cancel),
        ModalOutcome::Close,
        "{name}: Esc"
    );
}

fn every_row_kind() -> Modal {
    Modal::new(
        "Every control",
        vec![
            ModalRow::Heading("A form".into()),
            ModalRow::Input {
                key: "name".into(),
                label: "Name".into(),
                field: Field::with_text(""),
            },
            ModalRow::Choice {
                key: "tick".into(),
                label: "Tick".into(),
                selected: false,
            },
            ModalRow::select(
                "colour",
                "Colour",
                vec![SelectOption::new("a", "A"), SelectOption::new("b", "B")],
                "a",
            )
            .expect("a select"),
            ModalRow::list(
                "items",
                vec![ListItem::plain("one"), ListItem::plain("two")],
            ),
            ModalRow::Link {
                key: "details".into(),
                label: "Show details".into(),
            },
            ModalRow::Buttons {
                buttons: vec![
                    ModalButton::new("ok", "OK"),
                    ModalButton::new("other", "Other"),
                    ModalButton::new("cancel", "Cancel"),
                ],
                // **Cancel** is the panel's default — the button the brackets
                // mark.
                selected: 2,
            },
        ],
    )
}

#[test]
fn tab_walks_every_row_kind_with_a_ring_on_each() {
    walk("every row kind", every_row_kind());
}

#[test]
fn enter_and_space_activate_only_the_focused_control() {
    let mut m = every_row_kind();
    // The link: Space and Enter follow it, any other key does nothing.
    while !matches!(m.rows.get(m.focus), Some(ModalRow::Link { .. })) {
        m.key(FieldKey::Tab);
    }
    for k in [
        FieldKey::Char('a'),
        FieldKey::Left,
        FieldKey::Right,
        FieldKey::Delete,
    ] {
        assert_eq!(
            m.key(k),
            ModalOutcome::Keep,
            "{k:?} on a link must do nothing"
        );
    }
    assert_eq!(
        m.key(FieldKey::Char(' ')),
        ModalOutcome::Chosen("details".into())
    );
    assert_eq!(
        m.key(FieldKey::Submit),
        ModalOutcome::Chosen("details".into())
    );
    // A button: Enter presses the focused one, not its neighbour.
    m.key(FieldKey::Tab);
    assert_eq!(m.key(FieldKey::Submit), ModalOutcome::Chosen("ok".into()));
    m.key(FieldKey::Tab);
    assert_eq!(
        m.key(FieldKey::Submit),
        ModalOutcome::Chosen("other".into())
    );
    // A check box: Space toggles it, and a key typed while the focus is elsewhere does not.
    let tick = |m: &Modal| match &m.rows[2] {
        ModalRow::Choice { selected, .. } => *selected,
        _ => unreachable!(),
    };
    m.focus = 2;
    assert!(m.current_stop() == Some(Stop::Row(2)));
    assert!(!tick(&m));
    m.key(FieldKey::Char(' '));
    assert!(tick(&m), "Space toggles the focused check box");
    m.key(FieldKey::Tab);
    m.key(FieldKey::Char(' '));
    assert!(
        tick(&m),
        "Space with the focus on another control leaves the check box alone"
    );
}

fn host_key_unknown(can_store: bool) -> PromptRequest {
    PromptRequest::HostKeyUnknown {
        host: "web-1".into(),
        port: 22,
        algorithm: "ssh-ed25519".into(),
        sha256: "SHA256:abcdefghijklmnopqrstuvwxyz0123456789ABCDEFG".into(),
        md5: "aa:bb".into(),
        hex: "00:11".into(),
        bits: Some(256),
        strict: "ask".into(),
        can_store,
    }
}

#[test]
fn the_host_key_dialog_reaches_trust_connect_once_cancel_the_link_and_the_x() {
    for details in [false, true] {
        for can_store in [true, false] {
            let modal = prompt_modal_with(1, &host_key_unknown(can_store), details).unwrap();
            let buttons = if can_store { 3 } else { 2 };
            let stops = modal.stops();
            assert_eq!(
                stops
                    .iter()
                    .filter(|s| matches!(s, Stop::Button(..)))
                    .count(),
                buttons,
                "every button is a stop"
            );
            assert!(
                stops.iter().any(|s| matches!(s, Stop::Row(_))),
                "the link is a stop"
            );
            walk(
                &format!("host key unknown details={details} store={can_store}"),
                modal,
            );
        }
    }
}

#[test]
fn every_prompt_dialog_can_be_walked() {
    let requests = vec![
        PromptRequest::HostKeyChanged {
            host: "web-1".into(),
            port: 22,
            algorithm: "ssh-ed25519".into(),
            new_sha256: "SHA256:new".into(),
            new_md5: "aa".into(),
            new_hex: "00".into(),
            new_bits: Some(256),
            old_sha256: "SHA256:old".into(),
            old_md5: "bb".into(),
            old_hex: "11".into(),
            old_bits: Some(256),
            file: "known_hosts".into(),
            line: 3,
            connect_anyway_allowed: true,
            strict: "ask".into(),
        },
        PromptRequest::Password {
            host: "web-1".into(),
            port: 22,
            user: "demo".into(),
            attempts_left: 3,
            remember_offered: true,
            remember_default: false,
            stored_where: "the keychain".into(),
            last_error: None,
            host_key_just_accepted: false,
        },
        PromptRequest::Secret {
            prompt: "Token".into(),
            confirm: true,
        },
        PromptRequest::AiConfirm {
            tool: "run".into(),
            text: "ls".into(),
            host: "web-1".into(),
            reason: String::new(),
            rule: String::new(),
        },
        PromptRequest::VaultUnlock {
            path: "vault".into(),
            create: true,
            last_error: None,
            reason: None,
        },
        PromptRequest::Passphrase {
            path: "id_ed25519".into(),
            fingerprint: "SHA256:x".into(),
            attempts_left: 3,
            remember_offered: true,
            remember_default: false,
            stored_where: "the keychain".into(),
            last_error: None,
        },
        PromptRequest::AgentForward {
            host: "web-1".into(),
        },
        PromptRequest::AddKeysToAgent {
            path: "id_ed25519".into(),
        },
        PromptRequest::KeyboardInteractive {
            host: "web-1".into(),
            port: 22,
            user: "demo".into(),
            name: "".into(),
            instruction: "".into(),
            prompts: vec![emuterra_core::kbdint::KbdIntPrompt {
                prompt: "Password: ".into(),
                echo: false,
            }],
            saved_password_offered: true,
            remember_offered: true,
            remember_default: true,
            stored_where: "the keychain".into(),
            host_key_just_accepted: false,
        },
    ];
    for (i, request) in requests.iter().enumerate() {
        let modal = prompt_modal_with(i as u64, request, true).expect("a panel");
        walk(&format!("prompt #{i}"), modal);
    }
}

#[test]
fn the_other_dialogs_the_window_opens_can_be_walked() {
    use emuterra_ui::{connect_dialog, file_ops_dialog, keygen_dialog};
    walk(
        "connect",
        connect_dialog::modal(&connect_dialog::Defaults::default()),
    );
    walk(
        "keygen",
        keygen_dialog::modal(&keygen_dialog::Defaults::default()),
    );
    walk("rename", file_ops_dialog::rename_panel("a.txt"));
    walk("move", file_ops_dialog::move_panel("/tmp/a.txt"));
    walk("duplicate", file_ops_dialog::duplicate_panel("a copy.txt"));
    walk("new folder", file_ops_dialog::new_folder_panel());
    walk(
        "delete",
        file_ops_dialog::delete_panel(&["a.txt".to_string(), "b.txt".to_string()]),
    );
    walk("ai palette", emuterra_ui::ai_palette::modal());
    // The macro step editor: the list, the two fields and the two rows of
    // buttons are all stops, and the X is the last.
    use emuterra_session::macros::Step;
    walk(
        "macro steps",
        emuterra_ui::macro_steps::StepEditor::new(
            "demo",
            vec![Step::Keys(b"ls\r".to_vec()), Step::Sleep(500)],
        )
        .modal(),
    );
}
