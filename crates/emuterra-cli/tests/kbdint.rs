//! The design's keyboard-interactive, asked on the terminal.
//!
//! ## What is under test
//!
//! The **reader's** three rules and nothing else: a pipe is refused unless
//! the person says `--stdin`, the answers are read **one per prompt**, and a
//! prompt the server said not to echo is read with the terminal's echo off.
//!
//! The connect itself is the core's business, and the core's own tests drive
//! it against the fixture server; this file answers "what does the CLI do
//! with the question".

#![cfg(feature = "trust")]

use std::io::Cursor;

use emuterra_cli::kbdint::TtyKbdInt;
use emuterra_core::kbdint::{KbdIntAnswer, KbdIntAsker, KbdIntPrompt, KbdIntQuestion};

/// The secret that goes into a prompt.
const SECRET: &str = "MARKER-SECRET-123";

/// The question the CLI answers, with the design's remembering **off**.
fn question(prompts: &[(&str, bool)]) -> KbdIntQuestion {
    asking(prompts, false, false)
}

/// The same question with the two remembering facts a test changes: whether the
/// answer is a secret worth keeping at all, and whether the policy starts the
/// choice on.
fn asking(
    prompts: &[(&str, bool)],
    remember_offered: bool,
    remember_default: bool,
) -> KbdIntQuestion {
    KbdIntQuestion {
        host: "192.0.2.10".to_string(),
        port: 2222,
        user: "tester".to_string(),
        name: "Two-factor".to_string(),
        instruction: "Answer both questions".to_string(),
        prompts: prompts
            .iter()
            .map(|(text, echo)| KbdIntPrompt {
                prompt: (*text).to_string(),
                echo: *echo,
            })
            .collect(),
        saved_password_offered: false,
        remember_offered,
        remember_default,
        stored_where: "the system keychain".to_string(),
        host_key_just_accepted: false,
    }
}

/// A reader over a **pipe**: the test process's standard input is not a
/// terminal, and a test cannot arrange the real one.
fn pipe(text: &str, from_stdin: bool) -> TtyKbdInt {
    TtyKbdInt::new(
        Box::new(Cursor::new(text.as_bytes().to_vec())),
        false,
        from_stdin,
    )
}

#[test]
fn a_pipe_is_refused_unless_the_person_says_stdin() {
    let asker = pipe("", false);
    let answer = asker.ask(&question(&[("Code:", false)]));
    assert!(
        matches!(answer, KbdIntAnswer::Cancelled),
        "a pipe is a script, and a script's standard input is usually the output of \
         something else"
    );
}

#[test]
fn the_answers_are_read_one_per_prompt() {
    let asker = pipe("123456\nalice\n", true);
    let answer = asker.ask(&question(&[("Code:", false), ("Name:", true)]));
    match answer {
        KbdIntAnswer::Given {
            answers,
            use_saved,
            remember,
        } => {
            assert_eq!(answers.len(), 2, "one answer per prompt");
            assert_eq!(answers[0].expose(), "123456");
            assert_eq!(answers[1].expose(), "alice");
            assert!(!use_saved, "the CLI has no saved password to offer");
            assert!(
                !remember,
                "the CLI remembered an answer the question never offered to remember"
            );
        }
        KbdIntAnswer::Cancelled => panic!("the reader refused"),
    }
}

/// **The design's parity**, in the one place the command line answers a
/// keyboard-interactive exchange: the window draws a *Remember the password* box and
/// the terminal has no box to draw, so the policy's own default is the answer — and
/// `remember_offered` is the guard that keeps a code or a username out of the store.
/// Before this, neither front end remembered a keyboard-interactive answer at all,
/// and a host that authenticates that way asked again on every connect.
#[test]
fn the_command_line_remembers_the_password_when_the_policy_says_so() {
    let asker = pipe(&format!("{SECRET}\n"), true);
    let answer = asker.ask(&asking(
        &[("Password:", false)],
        true, /* the exchange asks for a secret */
        true, /* `ssh.save_passwords`, on by default */
    ));
    match answer {
        KbdIntAnswer::Given { remember, .. } => {
            assert!(remember, "the policy's default was not carried");
        }
        KbdIntAnswer::Cancelled => panic!("the reader refused"),
    }

    // The same question with **no secret to keep**: the code is not a password, and
    // `never` is not a box drawn unchecked.
    for (offered, default, what) in [
        (false, true, "an exchange that asks for no secret"),
        (true, false, "a policy of `ask`"),
        (false, false, "a policy of `never`"),
    ] {
        let asker = pipe("654321\n", true);
        let answer = asker.ask(&asking(&[("Code:", false)], offered, default));
        match answer {
            KbdIntAnswer::Given { remember, .. } => {
                assert!(!remember, "{what} is remembered by the command line anyway")
            }
            KbdIntAnswer::Cancelled => panic!("the reader refused"),
        }
    }
}

#[test]
fn the_answer_is_never_printed() {
    let asker = pipe(&format!("{SECRET}\n"), true);
    let answer = asker.ask(&question(&[("Code:", false)]));
    let text = format!("{answer:?}");
    assert!(
        !text.contains(SECRET),
        "the answer went through Debug: {text}"
    );
    assert!(text.contains("«redacted»"), "{text}");
}
