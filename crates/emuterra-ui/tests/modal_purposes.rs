//! `ModalPurpose::is_question()` says which dialogs may be modal, and every
//! purpose must be on one side of that rule.
//!
//! A dialog is modal when it asks a question the program cannot continue
//! without (a password, a passphrase, a changed host key, closing with live
//! sessions, an irreversible deletion, saving a successful typed SSH
//! connection), or when it is the per-session property sheet.
//!
//! The walk is over `ModalPurpose::ALL`, and `ALL` is compared with the
//! variants parsed out of `src/modal.rs`, so a new purpose that nobody
//! classified fails here.

use emuterra_ui::modal::ModalPurpose;

/// The enum itself, so the walk is compared with the variants that exist.
const SOURCE: &str = include_str!("../src/modal.rs");

/// The purposes that **may be a modal**.
const QUESTIONS: [&str; 5] = [
    "Prompt",
    "CloseConfirm",
    "Destructive",
    "Host",
    "TypedSshOffer",
];

/// The purposes that are **not** questions.
const OTHERS: [&str; 11] = [
    "Info",
    "Editor",
    "Manager",
    "Connect",
    "Rotate",
    "Preset",
    "Parallel",
    "Tunnels",
    "MoveToWindow",
    "Updates",
    "RemoteKeys",
];

/// A purpose's name.
///
/// **An exhaustive `match`**, not `Debug` and not a mirror of the enum's
/// declaration: a variant added tomorrow fails to compile **here**, which is
/// the first of the two ways a purpose that nobody classified is caught. (The
/// second is `every_purpose_is_classified`, for a variant that was named here
/// and left out of `ModalPurpose::ALL`.)
fn name(purpose: &ModalPurpose) -> &'static str {
    match purpose {
        ModalPurpose::Prompt(_) => "Prompt",
        ModalPurpose::CloseConfirm => "CloseConfirm",
        ModalPurpose::Destructive => "Destructive",
        ModalPurpose::Host => "Host",
        ModalPurpose::TypedSshOffer => "TypedSshOffer",
        ModalPurpose::Info => "Info",
        ModalPurpose::Editor => "Editor",
        ModalPurpose::Manager => "Manager",
        ModalPurpose::Connect => "Connect",
        ModalPurpose::Rotate => "Rotate",
        ModalPurpose::Preset => "Preset",
        ModalPurpose::Parallel => "Parallel",
        ModalPurpose::Tunnels => "Tunnels",
        ModalPurpose::MoveToWindow => "MoveToWindow",
        ModalPurpose::Updates => "Updates",
        ModalPurpose::RemoteKeys => "RemoteKeys",
    }
}

/// The variants `crates/emuterra-ui/src/modal.rs` declares, in declaration order.
///
/// ## Why the source is parsed
///
/// Because the guarantee is that a purpose nobody classified is a **failure**.
/// Two hand-written sides cannot answer it: a sixteenth variant, an arm in
/// `name()` (the only thing the compiler forces) and nothing else leaves both
/// sides and `ALL` at their old values. The enum is the one place that knows how
/// many variants exist, so it is read.
///
/// The parse is deliberately narrow: the lines between `pub enum ModalPurpose {`
/// and the column-zero `}` are doc comments, attributes and one variant each.
/// An attribute may share the line with its variant (`#[cfg(test)] Name,`), and
/// then the **line after the attribute** is the variant. A line that is none of
/// those is a **failure** — including an attribute that does not close on its
/// line, which this parse cannot read — because a parser that skipped
/// something would be the same silence in a new place.
fn variants_in_source() -> Vec<String> {
    const HEADER: &str = "pub enum ModalPurpose {";
    let start = SOURCE.find(HEADER).unwrap_or_else(|| {
        panic!(
            "`src/modal.rs` has no `{HEADER}` line — the enum this test parses is the set \
             the walk must be compared with, and a test that cannot find it would pass \
             without comparing anything"
        )
    });
    let body = &SOURCE[start + HEADER.len()..];
    let end = body.find("\n}").unwrap_or_else(|| {
        panic!(
            "`pub enum ModalPurpose` has no column-zero `}}` after it — the parser cannot \
             tell where the variants end, and would read the rest of the file as variants"
        )
    });
    let mut variants = Vec::new();
    for line in body[..end].lines() {
        let mut trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") {
            continue;
        }
        // A variant may carry its attribute on the **same** line. The
        // attribute is not the variant, but what follows its closing bracket
        // is, so the line is read past it. An attribute that closes the line
        // declares nothing by itself and is skipped. An attribute whose `]` is
        // not on its line cannot be read, and the file's own rule makes that a
        // failure rather than the silence the guard exists to refuse.
        if let Some(rest) = trimmed.strip_prefix("#[") {
            let Some(close) = rest.rfind(']') else {
                panic!(
                    "a line inside `pub enum ModalPurpose` opens an attribute that does not \
                     close on its line: {trimmed:?}. This parse cannot read the line, and \
                     skipping it would be the silence the guard exists to refuse."
                );
            };
            trimmed = rest[close + 1..].trim();
            if trimmed.is_empty() {
                continue;
            }
        }
        let variant: String = trimmed
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        assert!(
            !variant.is_empty(),
            "a line inside `pub enum ModalPurpose` is not a variant or a comment: \
             {trimmed:?}. Either the enum gained a shape this parse does not understand — \
             teach the parse — or the line belongs outside the enum."
        );
        variants.push(variant);
    }
    assert!(
        variants.iter().any(|v| v == "Info") && variants.iter().any(|v| v == "Updates"),
        "the parse of `pub enum ModalPurpose` found {variants:?}, which does not include \
         the enum's first (`Info`) and last (`Updates`) variants — it is not reading the \
         enum, and every comparison after it would be vacuous."
    );
    variants
}

/// Every purpose is on exactly one side, and `is_question` says which.
#[test]
fn every_purpose_is_classified() {
    // The set `ALL` walks and the set the enum declares must be the **same
    // set**. A count against the two sides cannot answer that: a sixteenth
    // variant with an arm in `name()` and nothing else leaves both sides and
    // `ALL` at their old lengths, and every test stays green.
    let declared = variants_in_source();
    let mut walked: Vec<&'static str> = ModalPurpose::ALL.iter().map(name).collect();
    walked.sort_unstable();
    let missing_from_all: Vec<&String> = declared
        .iter()
        .filter(|variant| !walked.contains(&variant.as_str()))
        .collect();
    let missing_from_enum: Vec<&'static str> = walked
        .iter()
        .filter(|name| !declared.iter().any(|variant| variant == *name))
        .copied()
        .collect();
    assert!(
        missing_from_all.is_empty() && missing_from_enum.is_empty(),
        "`ModalPurpose` declares {declared:?}, and `ModalPurpose::ALL` walks {walked:?}. \
         Declared but not walked: {missing_from_all:?} — that is a purpose nobody \
         classified, and it would become a modal or a page by accident. Walked but not \
         declared: {missing_from_enum:?} — that is an entry the enum deleted, and a walk \
         over it checks a name that no longer exists."
    );

    // The set comparison ties `ALL` to the enum; this count ties the two mirror
    // arrays to `ALL`. With the per-purpose `question ^ other` below, the
    // arrays' **union is exactly `ALL`**: a stray name in either array matches
    // no purpose, and the count is the only assertion that can see it — the
    // walk visits `ALL`, so a name nothing walks is never looked at.
    assert_eq!(
        ModalPurpose::ALL.len(),
        QUESTIONS.len() + OTHERS.len(),
        "`ModalPurpose::ALL` holds {} purposes while `QUESTIONS` and `OTHERS` hold {} — \
         their union must be exactly `ALL`. A stray name in either array matches no \
         purpose, so the side it was put on classifies nothing.",
        ModalPurpose::ALL.len(),
        QUESTIONS.len() + OTHERS.len()
    );

    let mut seen: Vec<&'static str> = Vec::new();
    for purpose in ModalPurpose::ALL {
        let name = name(purpose);
        assert!(
            !seen.contains(&name),
            "`ModalPurpose::ALL` names `{name}` twice. The second visit checks nothing the \
             first did not, and the set comparison above is spent on a duplicate."
        );
        seen.push(name);

        let question = QUESTIONS.contains(&name);
        let other = OTHERS.contains(&name);
        assert!(
            question ^ other,
            "`ModalPurpose::{name}` is on neither side of the rule, or on both. A purpose \
             nobody classified is a dialog that becomes a modal or a page by accident."
        );
        assert_eq!(
            purpose.is_question(),
            question,
            "`ModalPurpose::{name}` is classified as {} by this test's sides and as {} by \
             `is_question`. The predicate and the list are one rule, so they cannot \
             disagree.",
            if question {
                "a question"
            } else {
                "not a question"
            },
            if purpose.is_question() {
                "a question"
            } else {
                "not a question"
            }
        );
    }
}

/// The four that may be a modal, named one by one.
#[test]
fn the_questions_are_the_questions() {
    let questions = [
        ModalPurpose::Prompt(7),
        ModalPurpose::CloseConfirm,
        ModalPurpose::Destructive,
        ModalPurpose::Host,
    ];
    for purpose in questions {
        assert!(
            purpose.is_question(),
            "`ModalPurpose::{}` is a question the program cannot continue without (or the \
             per-session property sheet), and `is_question` says it is not — so the dialog \
             would stop being a modal.",
            name(&purpose)
        );
    }
}

/// Everything that is not a question is **not** a question, walked by name.
#[test]
fn everything_else_is_not_a_question() {
    let others = [
        ModalPurpose::Info,
        ModalPurpose::Editor,
        ModalPurpose::Manager,
        ModalPurpose::Connect,
        ModalPurpose::Rotate,
        ModalPurpose::Preset,
        ModalPurpose::Parallel,
        ModalPurpose::Tunnels,
        ModalPurpose::MoveToWindow,
        ModalPurpose::Updates,
        ModalPurpose::RemoteKeys,
    ];
    for purpose in others {
        assert!(
            !purpose.is_question(),
            "`ModalPurpose::{}` is a form, a list or a read-only panel — not a question the \
             program cannot continue without — and `is_question` classifies it as one. \
             Everything that is not a question is a page, a dock or an inline row.",
            name(&purpose)
        );
    }
}

/// The code's two sides are exactly the two lists above.
#[test]
fn the_two_sides_match_the_two_lists() {
    let side = |question: bool| {
        let mut names: Vec<&str> = ModalPurpose::ALL
            .iter()
            .filter(|purpose| purpose.is_question() == question)
            .map(name)
            .collect();
        names.sort_unstable();
        names
    };
    let sorted = |list: &[&'static str]| {
        let mut names = list.to_vec();
        names.sort_unstable();
        names
    };
    assert_eq!(side(true), sorted(&QUESTIONS), "the modal purposes changed");
    assert_eq!(
        side(false),
        sorted(&OTHERS),
        "the non-modal purposes changed"
    );
}
