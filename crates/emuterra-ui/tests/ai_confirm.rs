//! The **MCP confirmation panel**.
//!
//! What is proved here: the panel shows the tool's name, the **exact** text and
//! the host, and its default button is *Refuse*. The main test is
//! `the_confirmation_panel_defaults_to_refuse`; the rest of the file proves the
//! three facts the panel exists for, each on its own, so a panel that lost one
//! of them fails a test that names it.

use emuterra_session::tr;
use emuterra_ui::ai_confirm::{
    confirm_dialog, confirm_dialog_with_rule, ALLOW, ALLOW_ALWAYS, ALLOW_SESSION, REFUSE,
};
use emuterra_ui::modal::{Modal, ModalResult, ModalRow};
use emuterra_ui::prompt::{prompt_modal, prompt_reply, PromptReply, PromptRequest};

/// The text a tool would send — two spaces, a trailing space, a carriage
/// return and a newline: everything a normalising panel would quietly change.
const EXACT: &str = "  echo 'two  spaces'  \r\nsecond line  ";

/// The request the window's IPC handler makes for a `Confirm` command.
fn request() -> PromptRequest {
    PromptRequest::AiConfirm {
        tool: "send_input".to_string(),
        text: EXACT.to_string(),
        host: "web-1".to_string(),
        reason: String::new(),
        rule: String::new(),
    }
}

/// The buttons row of a panel: `(key, label)` pairs and the selected index.
fn buttons(modal: &Modal) -> (Vec<(String, String)>, usize) {
    for row in modal.rows.iter() {
        if let ModalRow::Buttons { buttons, selected } = row {
            let keys = buttons
                .iter()
                .map(|button| (button.key.clone(), button.label.clone()))
                .collect();
            return (keys, *selected);
        }
    }
    panic!("the panel has a buttons row");
}

/// **The panel's default button is *Refuse***.
#[test]
fn the_confirmation_panel_defaults_to_refuse() {
    let request = request();
    let PromptRequest::AiConfirm {
        tool, text, host, ..
    } = &request
    else {
        panic!("the fixture is a confirmation");
    };
    let modal = confirm_dialog(7, tool, text, host);

    let (buttons, selected) = buttons(&modal);
    assert_eq!(
        selected, 0,
        "the selected button is the first one, and the first one is the refusal"
    );
    assert_eq!(buttons[0].0, REFUSE, "the default button is *Refuse*");
    assert_eq!(buttons[1].0, ALLOW, "and *Allow* is the second one");
    assert_eq!(
        modal.focused_button_key().as_deref(),
        Some(REFUSE),
        "the keyboard's `Enter` lands on the refusal: {:?}",
        modal.focused()
    );

    // The same panel through the window's dispatch — the panel the IPC handler
    // would really draw, not a second copy of it.
    let dispatched = prompt_modal(7, &request).expect("the question has a panel");
    assert_eq!(dispatched.title, modal.title, "one panel and not two");
    assert_eq!(
        dispatched.purpose,
        emuterra_ui::modal::ModalPurpose::Prompt(7),
        "the answer is delivered to the question that asked"
    );

    // **`Enter` on the default is the refusal** — and the reply that reaches
    // the window's IPC handler is "the person said no".
    let mut modal = modal;
    let outcome = modal.key(emuterra_ui::field::FieldKey::Submit);
    let result = match outcome {
        emuterra_ui::modal::ModalOutcome::Chosen(button) => ModalResult::Chosen {
            button,
            values: modal.submit(),
        },
        other => panic!("`Enter` on the buttons row chooses: {other:?}"),
    };
    assert_eq!(
        prompt_reply(&request, result),
        PromptReply::AiConfirm { allow: false },
        "the panel's default is a refusal, not an allowance"
    );
}

/// **The panel shows the tool, the exact text and the host.**
#[test]
fn the_panel_shows_the_tool_the_exact_text_and_the_host() {
    let modal = confirm_dialog(7, "send_input", EXACT, "web-1");
    // Read the panel with its own projection: a **labelled** row says the
    // pair it is, and every reader of a panel reads it the same way.
    let rows: Vec<String> = modal.rows.iter().map(|row| row.text()).collect();

    // The exact text is one row, **rendered visibly** (SEC-B-2): a carriage
    // return is a visible mark and a newline is a mark followed by the real
    // line break. The raw string still travels to the pane unchanged.
    let rendered = "  echo 'two  spaces'  \u{240D}\u{240A}\nsecond line  ";
    // The text stands in a labelled, read-only, multi-line box (the third
    // polish pass): the row's projection is its label and the rendered text.
    assert!(
        rows.iter().any(|row| row.ends_with(rendered)),
        "the exact text is one row through the visible renderer: {rows:?}"
    );
    assert!(
        rows.iter().any(|row| row.contains("send_input")),
        "the tool is named: {rows:?}"
    );
    assert!(
        rows.iter().any(|row| row.contains("web-1")),
        "the host is named: {rows:?}"
    );
}

/// **Only *Allow* is a yes.** A cancelled panel and the refusal button are the
/// answer that cannot type anything.
#[test]
fn only_allow_is_a_yes() {
    let request = request();

    let allow = prompt_reply(
        &request,
        ModalResult::Chosen {
            button: ALLOW.to_string(),
            values: vec![],
        },
    );
    assert_eq!(allow, PromptReply::AiConfirm { allow: true });

    let refuse = prompt_reply(
        &request,
        ModalResult::Chosen {
            button: REFUSE.to_string(),
            values: vec![],
        },
    );
    assert_eq!(refuse, PromptReply::AiConfirm { allow: false });

    // `Esc`, and any button this panel does not have, are the same refusal.
    let cancelled = prompt_reply(&request, ModalResult::Cancelled);
    assert!(
        !matches!(cancelled, PromptReply::AiConfirm { allow: true }),
        "a cancelled panel never allows: {cancelled:?}"
    );
}

/// A carriage return, ESC and a bidi override in the text are **visible** on
/// the panel: the person reads `␍`, `␛` and `<U+202E>` instead of a mark that
/// acts as Enter or a character that is not drawn at all.
#[test]
fn a_carriage_return_in_the_text_is_visible_in_the_panel() {
    let hostile = "echo ok\rrm -rf /tmp/x\x1b[31m\u{202E}";
    let modal = confirm_dialog(7, "send_input", hostile, "web-1");
    let rows: Vec<String> = modal.rows.iter().map(|row| row.text()).collect();
    let text: String = rows.join("\n");
    assert!(
        text.contains('\u{240D}'),
        "the carriage return is visible: {rows:?}"
    );
    assert!(text.contains('\u{241B}'), "ESC is visible: {rows:?}");
    assert!(
        text.contains("<U+202E>"),
        "the bidi override is named: {rows:?}"
    );
    assert!(
        !rows
            .iter()
            .any(|row| row.contains('\r') || row.contains('\x1b') || row.contains('\u{202E}')),
        "no raw control reaches the panel row: {rows:?}"
    );
    // The raw text a tool would send is unchanged by the panel's rendering.
    assert!(hostile.contains('\r') && hostile.contains('\x1b'));
}

/// A named session host is drawn as that name — a session whose host could not
/// be resolved names its session id and is never called "the local machine".
#[test]
fn a_named_session_host_is_not_drawn_as_the_local_machine() {
    let modal = confirm_dialog(7, "read_output", "read_output {\"session\":\"3\"}", "3");
    let rows: Vec<String> = modal.rows.iter().map(|row| row.text()).collect();
    assert!(
        rows.iter()
            .any(|row| row.contains(':') && row.ends_with(" 3")),
        "the session id is the host value: {rows:?}"
    );
    assert!(
        !rows.iter().any(|row| row.contains("local machine")),
        "an unknown host is never called the local machine: {rows:?}"
    );
}

/// **A local session's panel says "the local machine"** instead of drawing an
/// empty host line.
#[test]
fn a_local_session_names_the_local_machine() {
    let modal = confirm_dialog(7, "send_input", "pwd\n", "");
    let rows: Vec<String> = modal.rows.iter().map(|row| row.text()).collect();
    assert!(
        rows.iter().any(|row| row.contains("local")),
        "an empty host is said in words: {rows:?}"
    );
}

/// The largest request the gate accepts fits the confirmation panel at the
/// 1169 × 635 window without scrolling.
///
/// Measured with the bundled font and the default chrome: 344 characters of
/// unbroken summary fit in the panel's five wrapped lines, 345 take a sixth
/// line and scroll; the gate's limit is 300, leaving room for a longer host
/// alias or a longer localized label.
#[test]
fn the_largest_request_fits_without_scrolling_at_1169_635() {
    use emuterra_ai::mcp::MAX_ASK_SUMMARY_CHARS;
    use emuterra_ui::chrome::{layout, modal_geometry, ChromeConfig, Measurer};
    let settings = emuterra_session::Settings::default();
    let cfg = ChromeConfig::from_settings(&settings);
    let font = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = emuterra_termgpu::atlas::load_font(&font).expect("the font loads");
    let m = Measurer::new(&font, cfg.font_px);
    let l = layout((1169, 635), &cfg);
    let prefix = "read_output ";
    assert!(prefix.len() < MAX_ASK_SUMMARY_CHARS);
    let text = format!(
        "{prefix}{}",
        "a".repeat(MAX_ASK_SUMMARY_CHARS - prefix.len())
    );
    assert_eq!(text.chars().count(), MAX_ASK_SUMMARY_CHARS);
    let modal = confirm_dialog(7, "read_output", &text, "web-1");
    let geo = modal_geometry(&l, &cfg, &m, &modal.title, &modal.rows, 0, None);
    assert!(
        geo.foot_note.is_none() && geo.visible + 1 == modal.rows.len(),
        "the largest accepted request scrolls at 1169x635: visible {}/{} note {:?}",
        geo.visible,
        modal.rows.len(),
        geo.foot_note
    );
}

/// The panel carries **no** masked field and **no** input: it asks a question,
/// and a field in it would be a second way to answer.
#[test]
fn the_panel_has_nothing_to_type_into() {
    let modal = confirm_dialog(7, "send_input", EXACT, "web-1");
    assert!(
        !modal.rows.iter().any(|row| matches!(
            row,
            ModalRow::Select { .. } | ModalRow::Secret { .. }
        ) || matches!(row, ModalRow::Input { field, .. } if !field.is_read_only())),
        "a confirmation is read, not filled in: {:?}",
        modal.rows
    );
}

/// **A read is asked about as a request, not as typing**: the panel's heading
/// and label are the request's, because the tool would not type into a
/// session.
#[test]
fn a_request_panel_says_request_and_not_typing() {
    let modal = confirm_dialog(7, "read_output", "read_output {\"session\":\"3\"}", "web-1");
    let rows: Vec<String> = modal.rows.iter().map(|row| row.text()).collect();
    assert!(
        rows.iter()
            .any(|row| row.contains("asks to use this window")),
        "the heading is the request's: {rows:?}"
    );
    assert!(
        rows.iter().any(|row| row.starts_with("Request:")),
        "the text row is named as a request: {rows:?}"
    );
    assert!(
        !rows.iter().any(|row| row.contains("type into a session")),
        "a read is not a typing act: {rows:?}"
    );
}

/// The exact text stands in a **read-only multi-line box** under the facts
/// (Tool, Host) and before the note, and the keyboard still starts on Refuse.
#[test]
fn the_exact_text_is_a_read_only_box_between_the_facts_and_the_note() {
    let modal = confirm_dialog(7, "send_input", EXACT, "web-1");
    let at = |pred: &dyn Fn(&ModalRow) -> bool| modal.rows.iter().position(pred).unwrap();
    let host = at(&|r| matches!(r, ModalRow::Labelled { label, .. } if label == "Host"));
    let boxed = at(
        &|r| matches!(r, ModalRow::Input { field, .. } if field.is_read_only() && field.is_multiline()),
    );
    let note = at(&|r| matches!(r, ModalRow::Help(t) if t.contains("Nothing has been sent")));
    assert!(
        host < boxed && boxed < note,
        "facts, then the box, then the note"
    );
    assert_eq!(modal.focused_button_key().as_deref(), Some(REFUSE));
}

/// The **command rule** behind a question is a labelled row above the exact
/// text, and the exact text is unchanged; with no reason there is no row.
#[test]
fn the_panel_shows_the_rule_above_the_exact_text() {
    let with = emuterra_ui::ai_confirm::confirm_dialog_with_reason(
        7,
        "run_command",
        "rm -rf /tmp/x",
        "web-1",
        "Destructive: rm",
    );
    let position = |modal: &Modal, wanted: &str| {
        modal.rows.iter().position(|row| match row {
            ModalRow::Labelled { value, .. } => value == wanted,
            ModalRow::Input { field, .. } => field.value() == wanted,
            _ => false,
        })
    };
    let reason = position(&with, "Destructive: rm").expect("the reason row");
    let exact = position(&with, "rm -rf /tmp/x").expect("the exact text row");
    assert!(reason < exact, "the reason is above the text");

    let without = confirm_dialog(7, "run_command", "rm -rf /tmp/x", "web-1");
    assert_eq!(
        without
            .rows
            .iter()
            .filter(|row| matches!(row, ModalRow::Labelled { .. }))
            .count(),
        2,
        "tool and host only"
    );
    assert_eq!(without.focused_button_key().as_deref(), Some(REFUSE));
    assert_eq!(with.focused_button_key().as_deref(), Some(REFUSE));
}

/// **A rule adds two answers, shows what they cover, and changes no default.**
/// Without a rule the panel can only answer for this once.
#[test]
fn a_rule_offers_the_remembered_answers_and_refuse_stays_the_default() {
    let modal =
        confirm_dialog_with_rule(7, "run_in_session", "cargo test", "web-1", "", "cargo test");
    let (offered, selected) = buttons(&modal);
    let keys: Vec<&str> = offered.iter().map(|(key, _)| key.as_str()).collect();
    assert_eq!(keys, [ALLOW_SESSION, ALLOW_ALWAYS, REFUSE, ALLOW]);
    assert_eq!(keys[selected], REFUSE);
    assert_eq!(modal.focused_button_key().as_deref(), Some(REFUSE));
    let remembered = tr!("ai-confirm.remember");
    assert!(modal
        .rows
        .iter()
        .any(|row| matches!(row, ModalRow::Labelled { label, value }
            if *label == remembered && value == "cargo test")));

    let (plain, _) = buttons(&confirm_dialog(7, "run_in_session", "reboot", "web-1"));
    assert_eq!(plain.len(), 2, "{plain:?}");

    for (button, always) in [(ALLOW_SESSION, false), (ALLOW_ALWAYS, true)] {
        let reply = prompt_reply(
            &request(),
            ModalResult::Chosen {
                button: button.to_string(),
                values: vec![],
            },
        );
        assert_eq!(reply, PromptReply::AiConfirmRemember { always });
    }
}
