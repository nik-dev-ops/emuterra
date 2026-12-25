//! The design's two trust dialogs, as panels.
//!
//! ## Why these are not in [`crate::prompt`]
//!
//! Because they are the two panels with **policy in the drawing**. Every other
//! prompt is a generic "heading, facts, buttons" and the policy is nowhere in it;
//! these two show it, and they are the only place in the window where a wrong
//! answer can cost somebody a server. Splitting them out is what lets the two be
//! read — and reviewed — as the security panels they are, rather than as two more
//! arms of a function whose third arm is a password prompt.
//!
//! ## Four rules every panel here obeys, and none of them is styling
//!
//! 1. **Every fact comes from the request.** Host, port, key type, both
//!    fingerprints in both spellings, the recorded `file:line` and the policy are
//!    all [`PromptRequest`] fields. Nothing is recomputed and nothing is written
//!    down twice: a fingerprint the window computed from the key itself would be a
//!    second implementation of `fingerprint_sha256`, and one that could disagree
//!    with the one in the file the trust decision is about.
//! 2. Both panels are asserted to open on it **through**
//!    [`prompt_reply`](crate::prompt::prompt_reply) and not only through the drawn
//!    rows: the gap between "drawn as Cancel" and "answers Cancel" is where a
//!    dialog that looks safe and answers unsafely lives.
//! 3. **A button is drawn only when it can be honoured.** No writable
//!    `known_hosts`, no "Trust and remember"; a policy other than
//!    `StrictHostKeyChecking no`, no "Connect anyway". Both flags arrive as facts
//!    from [`emuterra_core::host_key`], which is also where they are **enforced** —
//!    so a button drawn from the same fact cannot be a button the verifier refuses.
//! 4. **The changed panel says what the person is asked to do, and what happened,
//!    before it prints the fingerprints.**
//!
//! ## The changed panel is built to be **read against a note**
//!
//! The person deciding here is comparing two strings against something they cannot
//! look up from this window — the server's own out-of-band fingerprint, or a note
//! somebody wrote years ago. That is a **comparison**, and a comparison is only
//! safe when the two values can be lined up and moved without being retyped, so the
//! panel's shape is the comparison's shape:
//!
//! * the instruction is **whole** — one row, wrapped, never cut at its end where
//!   the reason lives;
//! * the two fingerprints are **labelled rows of one table**: the labels stand in
//!   the panel's one label column, so the two values begin at the **same x**;
//! * each value has **its own copy action**, reachable from the keyboard, because
//!   a retyped base-64 string is a compared string that is quietly wrong;
//! * where the recorded key lives — the `known_hosts` **file and line** — is not
//!   part of the comparison and is behind **Details**, with the raw forms.

use emuterra_session::tr;

use crate::modal::{Modal, ModalButton, ModalPurpose, ModalRow};
use crate::prompt::{
    PromptId, PromptRequest, CANCEL, CONNECT_ANYWAY, CONNECT_ONCE, REPLACE, TRUST_AND_SAVE,
};

/// The panel for the design's unknown-host question.
///
/// ## `can_store` decides the **first button**, not a footnote
///
/// `ssh.store_known_hosts = false`, a `UserKnownHostsFile /dev/null` and a list
/// with no writable path in it all arrive here as `can_store: false`, and all
/// three mean the same thing to a person: there is nowhere this key would be
/// remembered. "Trust and remember" would then connect and write nothing, which is
/// a button whose label is a lie — so it is **not drawn**, and
/// [`NOTHING_WILL_BE_SAVED`] says why in a sentence. "Connect once" is still
/// offered, because it is true: it does connect, and it says what it does.
pub fn unknown_dialog(id: PromptId, request: &PromptRequest) -> Modal {
    unknown_dialog_with(id, request, false)
}

/// [`unknown_dialog`] with the **details** (the MD5 form, the key's own bytes
/// and the policy) expanded or not.
///
/// ## The layout rules, shared with [`changed_dialog_with`]
///
/// One paragraph of explanation, **labelled** fingerprint rows, the raw forms
/// behind a "Show details" link, and the answer buttons in the **pinned
/// footer** ([`ModalRow::Pin`]): in a short window the body scrolls and the
/// buttons stay where they are.
pub fn unknown_dialog_with(id: PromptId, request: &PromptRequest, details: bool) -> Modal {
    let PromptRequest::HostKeyUnknown {
        host,
        port,
        algorithm,
        sha256,
        md5,
        hex,
        bits,
        strict,
        can_store,
    } = request
    else {
        return not_a_host_key_question(id);
    };

    let mut buttons = Vec::with_capacity(3);
    // **Cancel first**.
    //
    // The foot opens with *Cancel* and puts the action after it: the safe
    // answer is the one a person wants under the pointer when a stranger's key
    // is on the screen. *Cancel* pushed **last** would be turned by the foot's
    // own paint order into a foot that opened with *Connect once*.
    buttons.push(ModalButton::new(CANCEL, tr!("host-key.reject")));
    let cancel = 0;
    if *can_store {
        // **Trust and remember** is the routine first contact with a host: the
        // fingerprint is on the screen and the answer is the panel's one primary.
        // A red fill here would train a click-through; the filled danger is kept
        // for a CHANGED key.
        buttons.push(ModalButton::new(TRUST_AND_SAVE, tr!("host-key.accept-and-save")).primary());
        // **Connect once** is the other way through, and it is secondary: a
        // panel has **one** primary answer.
        buttons.push(ModalButton::new(CONNECT_ONCE, tr!("host-key.accept-once")));
    } else {
        // **Nothing can be remembered**, so *Connect once* is the only answer
        // left — and the only one that can be the primary.
        buttons.push(ModalButton::new(CONNECT_ONCE, tr!("host-key.accept-once")).primary());
    }

    // The host is the subject, the fingerprint is the fact, the raw forms are one
    // **Expander** whose summary is the key's type, and "nothing will be saved" is
    // an **InfoBar** and not two text rows. The warning first, then what to do,
    // then the fingerprint to compare: the key itself stands on its own row,
    // whole, in monospace.
    // The sentence comes first and the facts stand together after it.
    let mut rows = Vec::new();
    if !can_store {
        rows.push(ModalRow::InfoBar {
            tone: crate::modal::Tone::Warning,
            text: tr!("host-key.nothing-saved"),
        });
    }
    rows.push(ModalRow::Text(tr!(AUTHENTICITY)));
    rows.push(ModalRow::Labelled {
        label: tr!("host-key.host-label"),
        value: format!("{host}:{port}"),
    });
    // The same stacked fingerprint row as the changed-key dialog: a normal
    // label with Copy at its end, and the value whole below it.
    rows.push(ModalRow::GroupAction {
        key: COPY_FINGERPRINT.to_string(),
        heading: tr!("host-key.fingerprint-label"),
        label: tr!("button-copy"),
        plain: true,
    });
    rows.push(ModalRow::Code(sha256.clone()));
    rows.push(details_expander(
        details,
        algorithm,
        vec![
            ModalRow::Text(key_type_line(algorithm, *bits)),
            ModalRow::Text(md5.clone()),
            ModalRow::Text(hex.clone()),
            ModalRow::Text(tr!("host-key.strict-name", "policy" => strict.as_str())),
            ModalRow::Text(strict_meaning(strict)),
        ],
    ));
    finish(tr!(UNKNOWN_TITLE), rows, buttons, cancel, id, details)
}

/// The **Expander** that holds the raw forms and the policy: its header
/// says what is inside in one line (`summary`), and it opens in place — the
/// panel is not rebuilt, so the focus stays on the header that opened it.
fn details_expander(open: bool, summary: &str, rows: Vec<ModalRow>) -> ModalRow {
    ModalRow::Expander {
        key: DETAILS.to_string(),
        title: tr!("host-key.details-title"),
        summary: summary.to_string(),
        open,
        rows,
    }
}

/// What `StrictHostKeyChecking <policy>` means, in words - the bare option
/// name is cryptic to a person who never edited `ssh_config`.
fn strict_meaning(policy: &str) -> String {
    match policy {
        "ask" => tr!("host-key.policy-ask"),
        "yes" => tr!("host-key.policy-yes"),
        "no" => tr!("host-key.policy-no"),
        "accept-new" => tr!("host-key.policy-accept-new"),
        _ => tr!("host-key.policy-other"),
    }
}

/// The rows, the **pin** and the buttons - and the focus on the default
/// answer. The **details link** is focusable too, and so is each value's copy
/// link: when the disclosure was opened by the link, the link keeps the focus,
/// so the key that opened it is the key that closes it again.
fn finish(
    title: String,
    mut rows: Vec<ModalRow>,
    buttons: Vec<ModalButton>,
    cancel: usize,
    id: PromptId,
    details: bool,
) -> Modal {
    rows.push(ModalRow::Pin);
    rows.push(ModalRow::Buttons {
        buttons,
        selected: cancel,
    });
    let focus = if details {
        // **The details link by its key**, and not "the first link": the changed
        // panel has a link per value above it, and a focus that landed on
        // *Copy the saved fingerprint* would make `Enter` copy instead of
        // closing the disclosure the person had just opened.
        rows.iter()
            .position(|row| matches!(row, ModalRow::Expander { key, .. } if key == DETAILS))
    } else {
        None
    }
    .unwrap_or(rows.len() - 1);
    Modal::new_with_first_row(title, rows, crate::modal::FirstRowKind::Question)
        .with_focus(focus)
        .with_purpose(ModalPurpose::Prompt(id))
}

/// The panel for the design's changed-key question.
///
/// ## Both keys, both spellings, and the recorded one's place
///
/// A person deciding here is comparing this dialog against something they cannot
/// look up from here: the server's own out-of-band fingerprint, or a note somebody
/// wrote years ago. So the offered key is shown in **both** spellings, the recorded
/// key in both, and the recorded one's `file:line` is shown **too** — because a
/// profile with eight `Include`d config files leaves "127.0.0.1 is recorded with
/// SHA256:… and the server offers SHA256:…" without an answer to "which file says
/// this".
///
/// ## Where each of those lives, and why
///
/// The **comparison itself** is on the panel: the two SHA256 fingerprints as one
/// table with one label column, and a Copy link under each value. The **place** the
/// recorded key lives in, the second spelling of both keys, their raw bytes, their
/// length and the policy are behind **Details** — they are the facts a person goes
/// to when the first comparison did not settle it, and putting them in the body is
/// what made the body scroll and the two fingerprints begin at different x. Nothing
/// is dropped: every byte the older panel drew is still drawn, and `file:line` is
/// still a **line of the panel** once Details is open.
///
/// ## What "Connect anyway" means, and why it is rarely drawn
///
/// It connects **without rewriting the recorded line**, and it is offered only
/// under `StrictHostKeyChecking no` — `host_key.rs` refuses the answer under every
/// other policy, so drawing the button anywhere else would offer a control that
/// cannot be used. "Replace the key" is offered under every policy, because
/// replacing the line makes the key recorded and matching afterwards, which is the
/// decision `StrictHostKeyChecking yes` asks a person for.
pub fn changed_dialog(id: PromptId, request: &PromptRequest) -> Modal {
    changed_dialog_with(id, request, false)
}

/// [`changed_dialog`] with the details expanded or not.
///
/// ## What the rows are
///
/// A danger-styled panel (the window gives it the warning icon and the danger
/// border): the headline is the **title** ("HOST KEY CHANGED - possible
/// attack"), then the host, the **warning**, the **instruction**, and the two
/// SHA256 fingerprints as **labelled rows of one table** - `Saved fingerprint`
/// and `New fingerprint` - each with its own **Copy** link under it. What the
/// person is doing is comparing two strings against a note they cannot open
/// from here, so the two values start at the same x and each one can be taken
/// to the note without a character being retyped.
///
/// Everything that is **not** part of that comparison is behind "Show details":
/// what a changed key means, where the recorded key lives (the `known_hosts`
/// **file and line**), the key's type and length, both MD5 forms, both keys'
/// own bytes in hex and the policy. The buttons are the pinned footer, and
/// **Cancel** is the default.
pub fn changed_dialog_with(id: PromptId, request: &PromptRequest, details: bool) -> Modal {
    let PromptRequest::HostKeyChanged {
        host,
        port,
        algorithm,
        new_sha256,
        new_md5,
        new_hex,
        new_bits,
        old_sha256,
        old_md5,
        old_hex,
        old_bits,
        file,
        line,
        connect_anyway_allowed,
        strict,
    } = request
    else {
        return not_a_host_key_question(id);
    };

    let mut buttons = vec![
        // **Cancel first**: the refusal is the safe answer to a question about
        // somebody else's key.
        ModalButton::new(CANCEL, tr!("host-key.reject")),
    ];
    let cancel = 0;
    buttons.push(
        // **Replace the key** throws the recorded key away, so it wears the
        // danger fill — and it is **not** the primary: this panel has no
        // primary answer, because every answer here is a risk the person
        // takes.
        ModalButton::new(REPLACE, tr!("host-key.replace")).danger(),
    );
    if *connect_anyway_allowed {
        // **Connect anyway** accepts a key that does not match the recorded
        // one — the same risk, so the same fill.
        buttons.push(ModalButton::new(CONNECT_ANYWAY, tr!("host-key.connect-anyway")).danger());
    }

    let mut rows = vec![
        // The **fact** the panel exists to report comes first, in the danger
        // tone, then the instruction the person has to carry out, then
        // the facts together: the host and the two values to compare.
        ModalRow::InfoBar {
            tone: crate::modal::Tone::Error,
            text: tr!(CHANGED_WARNING),
        },
        ModalRow::Text(tr!(VERIFY)),
        ModalRow::Labelled {
            label: tr!("host-key.host-label"),
            value: format!("{host}:{port}"),
        },
        // The two values, each **alone on its own row**, under a row that names
        // it and carries its copy action.
        //
        // ## Why the value is not in a `Labelled` row's value column
        //
        // Because the panel's label column is **at least** 96 px (`chrome::input_label_columns`'
        // own floor) and a `SHA256:` string is 43 characters: in the 440–456 px panel a
        // 800- and 816-px window gives, the value column is then **narrower than the
        // fingerprint**, and `wrap_row_text` — which breaks at word boundaries and cuts a
        // word wider than the line — would cut it at its end. Cutting a *sentence* is the
        // defect `tests/look.rs::no_row_of_either_host_key_dialog_is_cut_at_the_capture_size`
        // was written for; cutting a **fingerprint** would be worse, and it is what the
        // two values are *for*. A `Text` row gets the whole inner width, so the string is
        // drawn whole at every size the product supports and both values begin at the
        // panel's own left edge — the same x, which is what the comparison needs.
        ModalRow::GroupAction {
            key: COPY_SAVED.to_string(),
            heading: tr!("host-key.saved-fingerprint"),
            label: tr!("button-copy"),
            plain: true,
        },
        // **One copy action per value.** A value a person has to compare against a
        // note they cannot open from this window is a value they must be able to
        // **move**, not retype: a retyped base-64 string differs from the byte it
        // was copied from by exactly the character nobody saw. The row is a
        // **link** — focusable, so `Tab`/`Down` reach it and `Enter` answers it —
        // and it is not an answer to the question: see [`COPY_SAVED`].
        ModalRow::Code(old_sha256.clone()),
        ModalRow::GroupAction {
            key: COPY_NEW.to_string(),
            heading: tr!("host-key.new-fingerprint"),
            label: tr!("button-copy"),
            plain: true,
        },
        ModalRow::Code(new_sha256.clone()),
    ];
    // The raw forms of **both** keys, the recorded key's **place**, the length of
    // each key and the policy — every fact the comparison does not need on the
    // first screen, under one **Expander**.
    rows.push(details_expander(
        details,
        algorithm,
        vec![
            ModalRow::Text(tr!(CHANGED_EXPLAIN)),
            ModalRow::Text(tr!(
                "host-key.recorded-in",
                "file" => file.as_str(),
                "line" => &line.to_string()
            )),
            ModalRow::Text(tr!(OFFERS)),
            ModalRow::Text(new_md5.clone()),
            ModalRow::Text(new_hex.clone()),
            ModalRow::Text(key_type_line(algorithm, *new_bits)),
            ModalRow::Text(tr!("host-key.recorded-details")),
            ModalRow::Text(old_md5.clone()),
            ModalRow::Text(old_hex.clone()),
            ModalRow::Text(recorded_key_type_line(*old_bits)),
            ModalRow::Text(tr!("host-key.strict-name", "policy" => strict.as_str())),
            ModalRow::Text(strict_meaning(strict)),
        ],
    ));
    finish(tr!(CHANGED_TITLE), rows, buttons, cancel, id, details)
}

/// The panel for a request that is **not** a host-key question.
///
/// ## Why it exists rather than a `panic!`
///
/// Because both functions take a `&PromptRequest` — the transport type, which has
/// three variants — and this crate does not use `panic!` for a value that arrived
/// from a caller. `prompt_modal` discriminates first, so the window never gets
/// here; a caller that does gets a panel saying so and a **Cancel**, which answers
/// `Cancelled` and therefore refuses the connect. A panic would take the window
/// down over a mistake made somewhere else.
///
/// A panel about a host key that does not say which host would be worse than no
/// panel at all, so this one says nothing about a key: the person who sees it
/// learns that the program is confused, which is the truth.
fn not_a_host_key_question(id: PromptId) -> Modal {
    Modal::new(
        tr!(NOT_A_HOST_KEY_QUESTION),
        vec![
            ModalRow::Text(tr!(NOT_A_HOST_KEY_QUESTION_BODY)),
            ModalRow::Buttons {
                buttons: vec![ModalButton::new(CANCEL, tr!("button-cancel"))],
                selected: 0,
            },
        ],
    )
    .with_purpose(ModalPurpose::Prompt(id))
}

/// The catalogue key of the unknown-host panel's title.
const UNKNOWN_TITLE: &str = "host-key.trust-title";

/// The title of the changed-host panel.
///
/// **Not** the warning text: the title is what a window's tab strip or taskbar
/// says, and it is where the word "changed" is worth having even when the panel's
/// own first row has been scrolled past.
const CHANGED_TITLE: &str = "host-key.changed-goal-title";

/// The changed panel's **first row** — a warning, in its own words.
const CHANGED_WARNING: &str = "host-key.changed-warning";

/// The design's unknown-host heading, and the whole of what is missing: nothing
/// has ever confirmed this host, so nothing here can be compared against anything.
const AUTHENTICITY: &str = "host-key.authenticity";

/// The line that carries the design's **length** beside the algorithm.
///
/// ## Why the length is in the same row as the algorithm
///
/// Because they are one fact about one key: "ssh-ed25519" says which kind and
/// "256 bits" says how big it is, and a person comparing a key against a note
/// wants both.
///
/// ## Why a key of an unknown kind says so
///
/// Because a number that was guessed is a number nobody can check, and this
/// dialog is about checking.
fn key_type_line(algorithm: &str, bits: Option<u32>) -> String {
    match bits {
        Some(bits) => tr!(
            "host-key.key-type-bits",
            "algorithm" => algorithm,
            "bits" => &bits.to_string()
        ),
        None => tr!("host-key.key-type-unknown", "algorithm" => algorithm),
    }
}

/// The line that carries the **recorded** key's length.
///
/// The recorded key's algorithm is not shown — the dialog shows the **offered**
/// key's, and the recorded line's `file:line` — so the length is on a line of
/// its own and says whose it is.
fn recorded_key_type_line(bits: Option<u32>) -> String {
    match bits {
        Some(bits) => tr!("host-key.recorded-bits", "bits" => &bits.to_string()),
        None => tr!("host-key.recorded-length-unknown"),
    }
}

/// The label above the two fingerprints the server is offering.
///
/// **Its own row**, for the reason the fingerprints are bare: see
/// [`changed_dialog`](crate::host_key_dialog::changed_dialog).
const OFFERS: &str = "host-key.offers";

/// The answer key of the "Show details" link: not an answer to the question -
/// the window opens or closes the disclosure and asks again.
pub const DETAILS: &str = "details";

/// The answer key of the link that puts the **saved** fingerprint on the
/// clipboard. Like [`DETAILS`] it is **not an answer**: the window copies, says
/// what it copied, and asks the same question again. A copy that closed the panel
/// would answer the question by accident.
pub const COPY_SAVED: &str = "copy-saved";

/// The answer key of the link that puts the fingerprint the server **offers** on
/// the clipboard. See [`COPY_SAVED`] for why it is not an answer either.
pub const COPY_NEW: &str = "copy-new";

/// The copy link of the unknown-host panel's one fingerprint.
pub const COPY_FINGERPRINT: &str = "copy-fingerprint";

/// The fingerprint [`COPY_SAVED`] and [`COPY_NEW`] name, for the window that has
/// to put **exact bytes** on the clipboard. This is the panel's own mapping — the
/// row and the value are built here, so the copy cannot be aimed at the other
/// key's value.
pub fn copied_fingerprint<'a>(request: &'a PromptRequest, key: &str) -> Option<&'a str> {
    if let PromptRequest::HostKeyUnknown { sha256, .. } = request {
        return (key == COPY_FINGERPRINT).then_some(sha256.as_str());
    }
    let PromptRequest::HostKeyChanged {
        old_sha256,
        new_sha256,
        ..
    } = request
    else {
        return None;
    };
    match key {
        COPY_SAVED => Some(old_sha256.as_str()),
        COPY_NEW => Some(new_sha256.as_str()),
        _ => None,
    }
}

/// The one instruction the changed panel asks the person to carry out.
const VERIFY: &str = "host-key.verify";

/// What a changed key **means** — the sentence the panel used to end its
/// instruction with, and which now stands on its own under Details.
const CHANGED_EXPLAIN: &str = "host-key.changed-explain";

/// The fallback panel's title.
const NOT_A_HOST_KEY_QUESTION: &str = "host-key.not-a-question";

/// The fallback panel's one line.
const NOT_A_HOST_KEY_QUESTION_BODY: &str = "host-key.not-a-question-body";
