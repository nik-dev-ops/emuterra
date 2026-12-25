//! **The design's host-key dialogs**: the two panels a person is asked to make a trust decision on,
//! and the claims about them that the decision rests on.
//!
//! ## What each test holds up, and why it is not the code restated
//!
//! | Test | Claim |
//! |---|---|
//! | [`the_unknown_dialog_names_the_host_both_fingerprints_and_the_policy`] | — |
//! | [`a_host_with_nothing_to_store_says_so_and_offers_no_button_that_cannot_act`] | a button that cannot do what it says is not drawn, and the reason is a sentence |
//! | [`the_changed_dialog_shows_both_keys_and_where_the_recorded_one_lives`] | two fingerprints **and** `file:line` — a profile with eight `Include`d configs has one answer to "which file says this" |
//! | [`connect_anyway_is_offered_exactly_when_the_policy_allows_it`] | the button is a **fact**, not a guess |
//! | [`both_dialogs_open_on_cancel`] | — |
//! | [`enter_on_a_freshly_opened_dialog_refuses`] | and the default holds **through** `prompt_reply`, not only in the panel |
//!
//! The last one is a separate test from the one before it because they answer
//! different questions: `both_dialogs_open_on_cancel` asks what the panel is drawn
//! with, and this one asks what a keystroke does. The gap between them is where a
//! dialog whose default is Cancel on screen and Connect under the caret lives, and
//! the only instrument that can see it is a key pressed at the panel.

use emuterra_ui::field::FieldKey;
use emuterra_ui::host_key_dialog::{
    changed_dialog, changed_dialog_with, copied_fingerprint, unknown_dialog, unknown_dialog_with,
    COPY_NEW, COPY_SAVED, DETAILS,
};
use emuterra_ui::modal::{Modal, ModalOutcome, ModalResult, ModalRow};
use emuterra_ui::prompt::{
    prompt_modal, prompt_reply, PromptId, PromptReply, PromptRequest, CANCEL, CONNECT_ANYWAY,
    CONNECT_ONCE, REPLACE, TRUST_AND_SAVE,
};

/// The id a freshly asked question gets. `FIRST_PROMPT_ID` is private, and the
/// point of a test here is the panel, not the counter.
const ID: PromptId = 1;

/// The `host:port` of the fixtures, written out so a test can assert on the
/// **heading** and not on the whole line.
const HOST_AND_PORT: &str = "192.0.2.10:2222";

fn unknown(can_store: bool) -> PromptRequest {
    PromptRequest::HostKeyUnknown {
        host: "192.0.2.10".to_string(),
        port: 2222,
        algorithm: "ssh-ed25519".to_string(),
        sha256: "SHA256:6DkKpFnxBmxZkEQk5t3nFMPfYoZ3Zf4Kowp0kTGVHbQ".to_string(),
        md5: "aa:bb:cc:dd:ee:ff:00:11:22:33:44:55:66:77:88:99".to_string(),
        hex: "00 11 22 33 44 55 66 77 88 99 aa bb cc dd ee ff".to_string(),
        bits: Some(256),
        strict: "ask".to_string(),
        can_store,
    }
}

fn changed(connect_anyway_allowed: bool) -> PromptRequest {
    PromptRequest::HostKeyChanged {
        host: "192.0.2.10".to_string(),
        port: 2222,
        algorithm: "ssh-ed25519".to_string(),
        new_sha256: "SHA256:1uQpR6mVdPWfTfL1o0HDCzHq3tGqz5mE1J5nq0kF0WY".to_string(),
        new_md5: "99:88:77:66:55:44:33:22:11:00:ff:ee:dd:cc:bb:aa".to_string(),
        new_hex: "11 22 33 44 55 66 77 88 99 aa bb cc dd ee ff".to_string(),
        new_bits: Some(256),
        old_sha256: "SHA256:6DkKpFnxBmxZkEQk5t3nFMPfYoZ3Zf4Kowp0kTGVHbQ".to_string(),
        old_md5: "aa:bb:cc:dd:ee:ff:00:11:22:33:44:55:66:77:88:99".to_string(),
        old_hex: "00 11 22 33 44 55 66 77 88 99 aa bb cc dd ee ff".to_string(),
        old_bits: Some(256),
        file: "/home/tester/.ssh/known_hosts".to_string(),
        line: 12,
        connect_anyway_allowed,
        strict: if connect_anyway_allowed {
            "no".to_string()
        } else {
            "ask".to_string()
        },
    }
}

/// The panel's rows as the strings a person reads.
fn lines(modal: &Modal) -> Vec<String> {
    let mut out = Vec::new();
    for row in &modal.rows {
        out.push(row.text());
        // An open expander's rows are part of what a person reads.
        if let ModalRow::Expander {
            open: true, rows, ..
        } = row
        {
            out.extend(rows.iter().map(ModalRow::text));
        }
    }
    out
}

/// The keys of the panel's **only** buttons row, or an empty vec if it has none.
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

// -- the length and the three forms ---------------------------------------------

/// The design's Host key row: "Algorithm, type, length, `SHA256:…`, MD5 colon
/// form, hex". "Algorithm, type, length, `SHA256:…`, MD5 colon form, hex".
///
/// ## Why this is a test and not a look at the code
///
/// Because the panel is the **only** place a person sees these, and a panel
/// that shows two of the three forms is a panel about a different key: the
/// SHA256 line and the MD5 line are two spellings of one fingerprint, and the
/// hex line is the key the fingerprint is computed over.
#[test]
fn the_host_key_panel_shows_the_key_length_and_three_fingerprint_forms() {
    // The raw forms are behind "Show details": the question is
    // asked again with the disclosure open.
    let request = unknown(true);
    let panel = unknown_dialog_with(ID, &request, true);
    let text = lines(&panel).join("\n");

    assert!(
        text.contains("ssh-ed25519 (256 bits)"),
        "the key length, beside the algorithm it belongs to: {text}"
    );
    assert!(
        text.contains("SHA256:6DkKpFnxBmxZkEQk5t3nFMPfYoZ3Zf4Kowp0kTGVHbQ"),
        "the SHA256 form — the one `ssh-keygen -l` prints: {text}"
    );
    assert!(
        text.contains("aa:bb:cc:dd:ee:ff:00:11:22:33:44:55:66:77:88:99"),
        "the MD5 colon form — the one a note written years ago holds: {text}"
    );
    assert!(
        text.contains("00 11 22 33 44 55 66 77 88 99 aa bb cc dd ee ff"),
        "the third form: the key's own bytes in hex: {text}"
    );

    // The **changed** panel shows the same three forms for the key the server
    // offers **and** for the key that is on the file — a person is comparing
    // two keys, and a panel that shows one of them in one form and the other
    // in another is a panel that cannot be compared.
    let changed = changed_dialog_with(ID, &changed(true), true);
    let changed_text = lines(&changed).join("\n");
    assert!(
        changed_text.contains("ssh-ed25519 (256 bits)"),
        "the offered key's length: {changed_text}"
    );
    assert!(
        changed_text.contains("11 22 33 44 55 66 77 88 99 aa bb cc dd ee ff"),
        "the offered key's own bytes in hex: {changed_text}"
    );
    assert!(
        changed_text.contains("00 11 22 33 44 55 66 77 88 99 aa bb cc dd ee ff"),
        "and the recorded key's own bytes in hex: {changed_text}"
    );
    assert!(
        changed_text.contains("The recorded key is 256 bits."),
        "and the recorded key's length: {changed_text}"
    );
}

// -- the unknown-host dialog ---------------------------------------------------

#[test]
fn the_unknown_dialog_names_the_host_both_fingerprints_and_the_policy() {
    let request = unknown(true);
    let panel = unknown_dialog_with(ID, &request, true);
    let text = lines(&panel).join("\n");

    // The title is the **catalogue's** sentence, and the catalogue is the one
    // place a word lives.
    assert_eq!(panel.title, "Trust this host?", "the title");
    assert!(
        text.contains(HOST_AND_PORT),
        "the panel must name the host and the port it is about: {text}"
    );
    assert!(
        text.contains("ssh-ed25519"),
        "the key type, which is what tells a person which of several keys this is: {text}"
    );
    assert!(
        text.contains("SHA256:6DkKpFnxBmxZkEQk5t3nFMPfYoZ3Zf4Kowp0kTGVHbQ"),
        "the SHA256 form — the one `ssh-keygen -l` prints: {text}"
    );
    assert!(
        text.contains("aa:bb:cc:dd:ee:ff:00:11:22:33:44:55:66:77:88:99"),
        "the MD5 colon form — the one a note written years ago holds: {text}"
    );
    assert!(
        text.contains("StrictHostKeyChecking is set to ask."),
        "the policy in force, which is why the program is asking at all: {text}"
    );
    assert!(
        text.contains("The authenticity of this host cannot be established."),
        "the sentence that says what is missing: {text}"
    );
}

/// The design's rule, and the one a dialog most easily breaks: **`can_store = false`
/// has no "Trust and remember" button**, because a button that cannot do what it
/// says is worse than a sentence saying it cannot be done.
#[test]
fn a_host_with_nothing_to_store_says_so_and_offers_no_button_that_cannot_act() {
    let request = unknown(false);
    let panel = unknown_dialog(ID, &request);
    let text = lines(&panel).join("\n");

    assert_eq!(
        button_keys(&panel),
        vec![CANCEL, CONNECT_ONCE],
        "without a writable known_hosts there is nothing for \"Trust and remember\" to do, \
         so it must not be drawn at all"
    );
    assert!(
        text.contains("Nothing will be saved"),
        "and the reason is said in words: {text}"
    );
    assert!(
        text.contains("known_hosts"),
        "named by the file it is about: {text}"
    );

    // …and the button is there when there **is** somewhere to write, so the test
    // above is about the flag and not about a panel that never had it.
    //
    // The **order**: the refusal first, then the answers.
    assert_eq!(
        button_keys(&unknown_dialog(ID, &unknown(true))),
        vec![CANCEL, TRUST_AND_SAVE, CONNECT_ONCE],
        "with a writable store all three answers are offered, the \
         refusal first"
    );
}

// -- the changed-host dialog ---------------------------------------------------

#[test]
fn the_changed_dialog_shows_both_keys_and_where_the_recorded_one_lives() {
    let request = changed(false);
    let panel = changed_dialog_with(ID, &request, true);
    let text = lines(&panel).join("\n");

    assert_eq!(
        panel.title, "Trust the changed host key?",
        "the title is the goal and the subject"
    );
    assert!(
        text.contains(HOST_AND_PORT),
        "the host and the port: {text}"
    );
    assert!(
        text.contains("SHA256:1uQpR6mVdPWfTfL1o0HDCzHq3tGqz5mE1J5nq0kF0WY"),
        "the key the server **offered**: {text}"
    );
    assert!(
        text.contains("99:88:77:66:55:44:33:22:11:00:ff:ee:dd:cc:bb:aa"),
        "the offered key's MD5 form as well — one spelling is not enough for a \
         comparison against a note: {text}"
    );
    assert!(
        text.contains("SHA256:6DkKpFnxBmxZkEQk5t3nFMPfYoZ3Zf4Kowp0kTGVHbQ"),
        "the key that is **recorded**: {text}"
    );
    assert!(
        text.contains("aa:bb:cc:dd:ee:ff:00:11:22:33:44:55:66:77:88:99"),
        "and the recorded key's MD5 form: {text}"
    );
    assert!(
        text.contains("/home/tester/.ssh/known_hosts") && text.contains("line 12"),
        "`file:line`, under Details. A config with eight `Include`d files has \
         exactly one answer to \"which file says this\": {text}"
    );
    assert!(
        text.contains("Someone could be intercepting this connection"),
        "the sentence that says why the answer matters: {text}"
    );
}

#[test]
fn connect_anyway_is_offered_exactly_when_the_policy_allows_it() {
    assert_eq!(
        button_keys(&changed_dialog(ID, &changed(false))),
        vec![CANCEL, REPLACE],
        "under `ask` the button is not drawn: the verifier refuses the answer anyway \
         (host_key.rs), and a dialog that offers what cannot be accepted teaches \
         people to ignore it"
    );
    assert_eq!(
        button_keys(&changed_dialog(ID, &changed(true))),
        vec![CANCEL, REPLACE, CONNECT_ANYWAY],
        "and under `no` it is — which is the only policy that allows it"
    );
}

// -- the default ---------------------------------------------------------------

#[test]
fn both_dialogs_open_on_cancel() {
    for panel in [
        unknown_dialog(ID, &unknown(true)),
        unknown_dialog(ID, &unknown(false)),
        changed_dialog(ID, &changed(true)),
        changed_dialog(ID, &changed(false)),
    ] {
        assert_eq!(
            selected_label(&panel),
            "Reject",
            "the default is refusal, and the default is what a stray \
             `Enter` answers"
        );
    }
}

/// The default has to hold **through the panel's own key handling and the mapping
/// out of it** — the gap between "the panel is drawn with Cancel selected" and "a
/// keystroke produces a refusal" is where a dialog that looks safe and answers
/// unsafely lives.
#[test]
fn enter_on_a_freshly_opened_dialog_refuses() {
    for (request, expected) in [
        (
            unknown(true),
            PromptReply::HostKeyUnknown(emuterra_core::host_key::UnknownDecision::Cancel),
        ),
        (
            unknown(false),
            PromptReply::HostKeyUnknown(emuterra_core::host_key::UnknownDecision::Cancel),
        ),
        (
            changed(false),
            PromptReply::HostKeyChanged(emuterra_core::host_key::ChangedDecision::Cancel),
        ),
        (
            changed(true),
            PromptReply::HostKeyChanged(emuterra_core::host_key::ChangedDecision::Cancel),
        ),
    ] {
        let mut panel = prompt_modal(ID, &request).expect("a host-key question has a panel");
        let outcome = panel.key(FieldKey::Submit);
        assert_eq!(
            outcome,
            ModalOutcome::Chosen(CANCEL.to_string()),
            "`Enter` on a freshly opened {request:?} answers the **selected** button"
        );
        assert_eq!(
            prompt_reply(&request, as_the_window_answers(outcome, &panel)),
            expected,
            "and the answer is a refusal, not a connection"
        );
    }
}

/// `ModalOutcome` → `ModalResult`, spelled as `TerminalApp::modal_press` spells it.
///
/// **Transcribed on purpose** rather than lifted into a `From` impl: the window's
/// three arms also read the panel's values on the way out and queue the result, and
/// a `From` that did not would be a second, shorter version of the same rule. This
/// file asserts the **dialog's** answer; `tests/host_key_window.rs` asserts the
/// window's, through the window.
fn as_the_window_answers(outcome: ModalOutcome, panel: &Modal) -> ModalResult {
    let values = panel.submit();
    match outcome {
        ModalOutcome::Close | ModalOutcome::Keep => ModalResult::Cancelled,
        ModalOutcome::Submit => ModalResult::Submitted(values),
        ModalOutcome::Chosen(button) => ModalResult::Chosen { button, values },
    }
}

/// `Esc` is the same refusal by a different key, and the window's `Esc` must not
/// leave the panel open — the button default is not the only way out.
#[test]
fn escape_on_a_freshly_opened_dialog_is_also_a_refusal() {
    let request = unknown(true);
    let mut panel = prompt_modal(ID, &request).expect("a host-key question has a panel");
    assert_eq!(panel.key(FieldKey::Cancel), ModalOutcome::Close);
    assert_eq!(
        prompt_reply(&request, ModalResult::Cancelled),
        PromptReply::Cancelled,
        "which the decider reads as a refusal"
    );
}

/// The panel carries the question's id, and that id is what a result is delivered
/// against — a panel built without it would answer whichever worker asked last.
#[test]
fn the_panel_carries_the_question_it_was_opened_for() {
    for panel in [
        unknown_dialog(ID, &unknown(true)),
        changed_dialog(ID, &changed(false)),
    ] {
        assert_eq!(
            panel.purpose,
            emuterra_ui::modal::ModalPurpose::Prompt(ID),
            "the id travels with the panel, so `answer_prompts` can match it"
        );
    }
}

// -- the fallback --------------------------------------------------------------

/// Both builders take a `&PromptRequest`, which has three variants, so one of them
/// can be handed the wrong one. The answer is a panel that says so and refuses —
/// **not** a `panic!`, which would take the window down over a mistake made in a
/// caller, and not a host-key dialog with empty rows, which would be a dialog about
/// a host nobody named.
#[test]
fn a_dialog_asked_for_the_wrong_question_says_so_and_refuses() {
    let password = PromptRequest::Password {
        host: "db-1".to_string(),
        port: 22,
        user: "root".to_string(),
        attempts_left: 3,
        remember_offered: true,
        remember_default: false,
        stored_where: "the system keyring".to_string(),
        last_error: None,
        host_key_just_accepted: false,
    };

    for panel in [unknown_dialog(ID, &password), changed_dialog(ID, &password)] {
        let text = lines(&panel).join("\n");
        assert!(
            text.contains("nothing to show"),
            "the panel must say it has nothing to show, rather than drawing a host \
             key dialog with empty rows: {text}"
        );
        assert_eq!(
            button_keys(&panel),
            vec![CANCEL],
            "and its only answer is the refusal"
        );
        assert_eq!(selected_label(&panel), "Cancel");
        assert_eq!(
            prompt_reply(
                &password,
                ModalResult::Chosen {
                    button: CANCEL.to_string(),
                    values: Vec::new(),
                }
            ),
            PromptReply::Cancelled,
            "which reaches the worker as `Cancelled` — the decider's `Cancel`"
        );
    }
}

// -- Layout rules ---------------------------------------------------

/// The rows before the pin, as text.
fn body(modal: &Modal) -> Vec<String> {
    let pin = modal
        .rows
        .iter()
        .position(|r| matches!(r, ModalRow::Pin))
        .expect("the dialog has a pinned footer");
    let mut out = Vec::new();
    for row in &modal.rows[..pin] {
        out.push(row.text());
        if let ModalRow::Expander {
            open: true, rows, ..
        } = row
        {
            out.extend(rows.iter().map(ModalRow::text));
        }
    }
    out
}

#[test]
fn both_dialogs_pin_their_buttons_and_keep_the_raw_forms_behind_details() {
    for panel in [
        unknown_dialog(ID, &unknown(true)),
        changed_dialog(ID, &changed(true)),
    ] {
        let pin = panel
            .rows
            .iter()
            .position(|r| matches!(r, ModalRow::Pin))
            .expect("a pinned footer");
        assert!(
            matches!(panel.rows.get(pin + 1), Some(ModalRow::Buttons { .. }))
                && pin + 2 == panel.rows.len(),
            "the footer is the buttons row, and nothing is after it"
        );
        let text = body(&panel).join("\n");
        assert!(
            !text.contains("00 11 22 33") && !text.contains("aa:bb:cc"),
            "the raw blobs are not in the collapsed dialog: {text}"
        );
        assert!(
            panel.rows.iter().any(
                |r| matches!(r, ModalRow::Expander { key, open: false, .. } if key == DETAILS)
            ),
            "the disclosure is a closed expander"
        );
    }
}

/// **The comparison's shape**: the two fingerprints are two rows of **one labelled
/// table**, each with its own copy link, and the instruction that says what to do
/// with them stands **above** them as a row of its own.
///
/// ## Why this is a test and not a look at the code
///
/// Because the older panel glued each fingerprint onto the end of a different
/// sentence — `Recorded (<path>:<line>): SHA256:…` under `Offered now: SHA256:…` —
/// and the two values therefore began at two different places. A person comparing
/// two base-64 strings reads them **down a column**.
#[test]
fn the_changed_dialog_is_a_table_of_two_fingerprints_with_a_copy_link_each() {
    let panel = changed_dialog(ID, &changed(false));
    let rows = body(&panel);
    assert_eq!(panel.title, "Trust the changed host key?");

    // Each value is **alone on its row**, under the row that names it and
    // carries its copy action: the two rows the person compares are then two
    // strings at one x, each whole, each reachable by its own action.
    let named = |name: &str| {
        panel
            .rows
            .iter()
            .position(|r| matches!(r, ModalRow::GroupAction { heading, .. } if heading == name))
    };
    let saved = named("Saved fingerprint").expect("the saved fingerprint's row");
    let offered = named("New fingerprint").expect("the new fingerprint's row");
    let value_of = |row: usize| match panel.rows.get(row + 1) {
        // The value is a monospace `Code` row.
        Some(ModalRow::Code(t)) => t.clone(),
        other => panic!("the row under the label is the value, not {other:?}"),
    };
    assert_eq!(
        value_of(saved),
        "SHA256:6DkKpFnxBmxZkEQk5t3nFMPfYoZ3Zf4Kowp0kTGVHbQ",
        "the saved key, whole and alone: {rows:?}"
    );
    assert_eq!(
        value_of(offered),
        "SHA256:1uQpR6mVdPWfTfL1o0HDCzHq3tGqz5mE1J5nq0kF0WY",
        "the offered key, whole and alone: {rows:?}"
    );

    // **One copy action per value**, on the value's own label row.
    let actions: Vec<String> = panel
        .rows
        .iter()
        .filter_map(|r| match r {
            ModalRow::GroupAction { key, .. } => Some(key.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        actions,
        vec![COPY_SAVED.to_string(), COPY_NEW.to_string()],
        "the saved one's action, then the new one's: {actions:?}"
    );
    assert_eq!(
        panel.rows[saved]
            .text()
            .split_once(" \u{b7} ")
            .map(|(_, what)| what),
        Some("Copy"),
        "the action says what it does in the same word the rest of the window uses"
    );
    let links: Vec<String> = panel
        .rows
        .iter()
        .filter_map(|r| match r {
            ModalRow::Expander { key, .. } => Some(key.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        links,
        vec![DETAILS.to_string()],
        "and one disclosure, an expander: {links:?}"
    );

    // The **instruction** is a row of its own, and the values come after it. It
    // is no longer the tail of the paragraph that says what a changed key means,
    // because that tail is what got cut.
    let instruction = "Verify the new fingerprint with the server administrator \
                        before replacing the saved key.";

    // The instruction used to be the **tail** of the paragraph that said what a
    // changed key means, and a tail is what an ellipsized row loses. The
    // warning first, then what to do; the facts (host, fingerprints) stand
    // together after the sentence.
    assert_eq!(
        rows[0], "The key this server offers does not match the recorded one.",
        "the fact that made the panel appear comes first: {rows:?}"
    );
    assert_eq!(
        rows[1], instruction,
        "and the instruction is the sentence under it: {rows:?}"
    );
    assert_eq!(
        rows[2],
        format!("Host: {HOST_AND_PORT}"),
        "the panel names the host it is about: {rows:?}"
    );
    assert!(
        matches!(
            panel
                .rows
                .iter()
                .find(|r| matches!(r, ModalRow::InfoBar { .. })),
            Some(ModalRow::InfoBar {
                tone: emuterra_ui::modal::Tone::Error,
                ..
            })
        ),
        "the warning is drawn in the danger tone"
    );
}

/// The `known_hosts` **file and line** moved behind Details, and nothing else
/// did: the provenance is out of the body because it is the
/// half that pushed the two values apart and made the body scroll, not because
/// a person deciding does not need it.
#[test]
fn the_changed_dialog_keeps_the_provenance_and_every_raw_form_behind_details() {
    let collapsed = body(&changed_dialog(ID, &changed(false)));
    assert!(
        !collapsed.iter().any(|r| r.contains("known_hosts")),
        "the path is not in the collapsed body — it is what made the recorded \
         row longer than the value it labelled: {collapsed:?}"
    );
    assert!(
        !collapsed.iter().any(|r| r.contains("key type")),
        "the key's type and length are the fact a person goes to after the \
         comparison did not settle it: {collapsed:?}"
    );

    let open = body(&changed_dialog_with(ID, &changed(false), true));
    assert!(
        open.iter()
            .any(|r| r.contains("Someone could be intercepting this connection")),
        "what a changed key **means** is the first thing under Details — the \
         rule is that no warning is taken away, only placed where \
         the comparison does not have to fight it for room: {open:?}"
    );
    assert!(
        open.iter()
            .any(|r| r.contains("/home/tester/.ssh/known_hosts") && r.contains("12")),
        "with Details open the panel says **which file and which line** — a \
         profile with eight `Include`d configs has one answer to that: {open:?}"
    );
    assert!(
        open.iter().any(|r| r.contains("Key type: ssh-ed25519")),
        "and the offered key's type and length are there too: {open:?}"
    );
    // Both MD5 forms, both hex forms and the policy are still behind Details, as
    // they were before.
    for bytes in [
        "99:88:77:66:55:44:33:22:11:00:ff:ee:dd:cc:bb:aa",
        "aa:bb:cc:dd:ee:ff:00:11:22:33:44:55:66:77:88:99",
        "11 22 33 44 55 66 77 88 99 aa bb cc dd ee ff",
        "00 11 22 33 44 55 66 77 88 99 aa bb cc dd ee ff",
        "StrictHostKeyChecking",
    ] {
        assert!(
            open.iter().any(|r| r.contains(bytes)),
            "{bytes} is still a row of the opened panel: {open:?}"
        );
        assert!(
            !collapsed.iter().any(|r| r.contains(bytes)),
            "{bytes} is not on the screen until the person asks for it: {collapsed:?}"
        );
    }
}

/// **Which bytes each link copies** is decided in the panel that draws the row,
/// not in the window that presses it. A second mapping of the same pair — in
/// the window, in a test, anywhere — is a mapping that can disagree with the
/// row, and here a disagreement is a person putting the **other** key's
/// fingerprint on the clipboard and comparing it against a note.
#[test]
fn each_copy_link_names_the_fingerprint_it_copies() {
    for request in [changed(false), changed(true)] {
        assert_eq!(
            copied_fingerprint(&request, COPY_SAVED),
            Some("SHA256:6DkKpFnxBmxZkEQk5t3nFMPfYoZ3Zf4Kowp0kTGVHbQ"),
            "the saved link copies the row above it"
        );
        assert_eq!(
            copied_fingerprint(&request, COPY_NEW),
            Some("SHA256:1uQpR6mVdPWfTfL1o0HDCzHq3tGqz5mE1J5nq0kF0WY"),
            "the new link copies the row above it"
        );
    }
    // A link key that is not a copy key copies **nothing**: the window asks this
    // before it touches the clipboard, so an unknown key cannot be answered with
    // one of the two values.
    assert_eq!(copied_fingerprint(&changed(false), DETAILS), None);
    assert_eq!(copied_fingerprint(&changed(false), CANCEL), None);
    // …and the same answer for the question that has only one key to show.
    assert_eq!(copied_fingerprint(&unknown(true), COPY_SAVED), None);
}

/// A copy is **not a trust decision**. `prompt_reply` answers Cancel for any key
/// it does not know, which is the safe direction — and `Enter` on a freshly
/// opened panel must still be Cancel with the two links above the foot.
#[test]
fn the_copy_links_are_not_answers_and_cancel_stays_the_default() {
    for key in [COPY_SAVED, COPY_NEW] {
        let reply = prompt_reply(
            &changed(true),
            ModalResult::Chosen {
                button: key.to_string(),
                values: Vec::new(),
            },
        );
        assert_eq!(
            reply,
            PromptReply::HostKeyChanged(emuterra_core::host_key::ChangedDecision::Cancel),
            "a copy key reaching the answer path is a window bug, and the answer \
             it must never produce is a connection"
        );
    }
    let panel = changed_dialog(ID, &changed(true));
    assert_eq!(selected_label(&panel), "Reject");
    assert_eq!(panel.focused_button_key(), Some(CANCEL.to_string()));
}

/// **The disclosure's own focus rule.** `Show details` is opened from the link
/// and closed from the same place; the panel now has three links, and the focus
/// has to stay on the one that was pressed. A focus that landed on the **first**
/// link would make the key that opened the disclosure copy a fingerprint instead
/// of closing it — a keystroke with an effect nobody pressed.
#[test]
fn opening_details_keeps_the_focus_on_the_details_link() {
    let open = changed_dialog_with(ID, &changed(true), true);
    assert!(
        matches!(
            open.focused(),
            Some(ModalRow::Expander { key, .. }) if key == DETAILS
        ),
        "the details link holds the focus when the disclosure is open: {:?}",
        open.focused()
    );
    // **One copy action per value** is a stop of the keyboard's own walk, and
    // the disclosure's link keeps the focus when it is the thing that was
    // pressed.
    let stops = open.stops();
    for key in [COPY_SAVED, COPY_NEW] {
        let at = open
            .rows
            .iter()
            .position(|r| {
                matches!(
                    r,
                    ModalRow::GroupAction { key: k, .. } if k == key
                )
            })
            .expect("the panel has the copy action");
        assert!(
            stops.contains(&emuterra_ui::modal::Stop::Row(at)),
            "`{key}` at row {at} is a focus stop"
        );
    }
}

#[test]
fn the_first_contact_dialog_has_a_labelled_fingerprint() {
    let rows = body(&unknown_dialog(ID, &unknown(true)));
    // The label row, then the value alone in monospace.
    let at = rows
        .iter()
        .position(|r| r.starts_with("Fingerprint"))
        .unwrap_or_else(|| panic!("{rows:?}"));
    assert_eq!(
        rows.get(at + 1).map(String::as_str),
        Some("SHA256:6DkKpFnxBmxZkEQk5t3nFMPfYoZ3Zf4Kowp0kTGVHbQ"),
        "{rows:?}"
    );
}

#[test]
fn the_details_link_is_not_an_answer_and_the_default_stays_cancel() {
    let panel = changed_dialog(ID, &changed(true));
    // The focus opens on the buttons row, whose default is Cancel - not on the
    // link above it.
    assert!(
        matches!(panel.focused(), Some(ModalRow::Buttons { .. })),
        "the buttons row has the focus: {:?}",
        panel.focused()
    );
    // The disclosure's own key refuses if it is ever treated as an answer.
    let reply = prompt_reply(
        &changed(true),
        ModalResult::Chosen {
            button: DETAILS.to_string(),
            values: Vec::new(),
        },
    );
    assert_eq!(
        reply,
        PromptReply::HostKeyChanged(emuterra_core::host_key::ChangedDecision::Cancel)
    );
    // Open, the expander is open and holds the focus.
    let open = changed_dialog_with(ID, &changed(true), true);
    assert!(matches!(
        open.focused(),
        Some(ModalRow::Expander { open: true, .. })
    ));
}
