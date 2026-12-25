//! The IPC protocol, as tests.
//!
//! Six claims, one test each, and every one of them is a claim a **happy
//! path** cannot make:
//!
//! 1. `a_request_round_trips_through_a_frame`.
//! 2. `an_oversized_length_is_refused_before_the_body_is_read` — the reader
//!    **panics** if it is asked for more than four bytes, so the test fails
//!    loudly if the body is read before the length is measured.
//! 3. `a_truncated_frame_is_an_error_not_a_hang` — a frame that stops in the
//!    middle is an **error**, not a wait for bytes that never come.
//! 4. `an_unknown_version_is_answered_with_the_versions_this_build_speaks`.
//! 5. `the_unbuilt_command_answers_not_built_with_its_phase` — the
//!    reserved command answers with the phase that builds it.
//! 6. `a_secret_answer_is_redacted_in_debug` — the `Debug` of an answer that
//!    carries a secret prints `«redacted»` and not the secret.

use std::io::{self, Read};

use emuterra_ipc::protocol::{
    read_frame, write_frame, Answer, Command, ErrorCode, FrameError, Request, Response,
    ResponseData, SecretAnswer, BUILT_COMMANDS, PHASE_PARALLEL, PHASE_TRANSFER, PROTOCOL_VERSION,
    RESERVED_COMMANDS, SUPPORTED_VERSIONS,
};
use serde_json::Value;

/// A bound for the frames of these tests: 1 MiB, the default of
/// `cli.ipc_max_message_bytes`.
///
/// **It is written out and not read from the schema**, because this crate
/// does not depend on `emuterra-session` and because a test that read the
/// schema's default would pass whatever the schema said — including a bound
/// of zero, which every frame would fail.
const TEST_MAX: u64 = 1024 * 1024;

/// A reader that **panics** if it is asked for more than four bytes.
///
/// It is the instrument of claim 2: the body of an over-long frame must never
/// be read, and the only way to prove that is to make reading it impossible.
struct FourBytesOnly {
    data: Vec<u8>,
    position: usize,
}

impl Read for FourBytesOnly {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let asked = buf.len();
        assert!(
            asked <= 4,
            "the body was read before the length was checked: {asked} bytes were asked for"
        );
        let left = self.data.len().saturating_sub(self.position);
        let n = left.min(buf.len());
        buf[..n].copy_from_slice(&self.data[self.position..self.position + n]);
        self.position += n;
        Ok(n)
    }
}

#[test]
fn a_request_round_trips_through_a_frame() {
    let request = Request {
        v: PROTOCOL_VERSION,
        id: 7,
        cmd: Command::OpenTab {
            hosts: vec!["web-1".to_string(), "db-1".to_string()],
            layout: Some("quad".to_string()),
            focus: true,
            title: None,
        },
    };

    let mut bytes = Vec::new();
    write_frame(&mut bytes, &request, TEST_MAX).expect("the request fits");

    // A round trip through this crate's own reader would pass even if the
    // shape were something else, so the bytes are read here.
    let length = u32::from_le_bytes(bytes[..4].try_into().expect("four bytes"));
    assert_eq!(
        length as usize,
        bytes.len() - 4,
        "the length is the body's length"
    );
    let body: Value = serde_json::from_slice(&bytes[4..]).expect("the body is JSON");
    assert_eq!(body["v"], 1);
    assert_eq!(body["id"], 7);
    assert_eq!(body["cmd"], "OpenTab");
    assert_eq!(body["args"]["hosts"][0], "web-1");
    assert_eq!(body["args"]["hosts"][1], "db-1");
    assert_eq!(body["args"]["layout"], "quad");
    assert_eq!(body["args"]["focus"], true);
    assert!(body["args"]["title"].is_null(), "an absent value is null");

    let mut reader = bytes.as_slice();
    let back: Request = read_frame(&mut reader, TEST_MAX).expect("the frame is whole");
    assert_eq!(back, request);
    assert!(reader.is_empty(), "the frame was read to the end");
}

#[test]
fn an_oversized_length_is_refused_before_the_body_is_read() {
    // A frame that declares a megabyte, with a bound of a kilobyte — and
    // **no body behind it**, because the body must never be read.
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&(1024u32 * 1024).to_le_bytes());
    bytes.extend_from_slice(b"the body of a frame that must not be read");

    let mut reader = FourBytesOnly {
        data: bytes,
        position: 0,
    };
    let result: Result<Request, FrameError> = read_frame(&mut reader, 1024);
    match result {
        Err(FrameError::TooLarge { length, max }) => {
            assert_eq!(length, 1024 * 1024);
            assert_eq!(max, 1024);
        }
        other => panic!("an over-long frame must be refused, not read: {other:?}"),
    }
}

#[test]
fn a_truncated_frame_is_an_error_not_a_hang() {
    let request = Request {
        v: PROTOCOL_VERSION,
        id: 1,
        cmd: Command::Ping,
    };
    let mut bytes = Vec::new();
    write_frame(&mut bytes, &request, TEST_MAX).expect("the request fits");

    // The body is cut in half.
    let cut = bytes.len() - 4;
    let mut truncated = bytes[..cut].to_vec();
    truncated.truncate(bytes.len() - 2);

    let mut reader = truncated.as_slice();
    let result: Result<Request, FrameError> = read_frame(&mut reader, TEST_MAX);
    match result {
        Err(FrameError::Truncated { expected, read }) => {
            assert!(
                read < expected,
                "a truncated frame is short: {read} of {expected}"
            );
        }
        other => panic!("a truncated frame must be an error: {other:?}"),
    }

    // And a stream that ends **between** frames is not a truncation: it is
    // the end of the conversation.
    let mut empty: &[u8] = &[];
    let result: Result<Request, FrameError> = read_frame(&mut empty, TEST_MAX);
    assert!(matches!(result, Err(FrameError::Eof)), "{result:?}");
}

#[test]
fn an_unknown_version_is_answered_with_the_versions_this_build_speaks() {
    let request = Request {
        v: 99,
        id: 42,
        cmd: Command::Ping,
    };
    assert!(
        !request.version_is_supported(),
        "99 is not a version this build speaks"
    );

    let answer = request.version_refusal();
    assert_eq!(answer.id, 42, "the answer names the request it answers");
    match &answer.response {
        Response::Err { code, message } => {
            assert_eq!(*code, ErrorCode::Version);
            for version in SUPPORTED_VERSIONS {
                assert!(
                    message.contains(&version.to_string()),
                    "the message must name the version this build speaks \
                     ({SUPPORTED_VERSIONS:?}): {message}"
                );
            }
            assert!(
                message.contains("99"),
                "the message says what was asked: {message}"
            );
        }
        other => panic!("an unknown version is answered, not carried out: {other:?}"),
    }
}

#[test]
fn the_unbuilt_command_answers_not_built_with_its_phase() {
    let reserved = vec![(
        Command::ParallelRun {
            targets: vec!["web-1".to_string()],
            cmd: "uptime".to_string(),
            parallelism: Some(2),
            timeout_ms: Some(1000),
            output: None,
        },
        PHASE_PARALLEL,
    )];
    assert_eq!(
        reserved.len(),
        RESERVED_COMMANDS.len(),
        "every reserved command is in this table"
    );

    for (command, phase) in reserved {
        assert!(!command.is_built(), "{} is not built yet", command.name());
        let answer = command
            .not_built_answer(5)
            .expect("a reserved command has a not-built answer");
        match &answer.response {
            Response::Err { code, message } => {
                assert_eq!(
                    *code,
                    ErrorCode::NotBuilt { phase },
                    "{} answers with its phase",
                    command.name()
                );
                assert!(
                    message.contains("not supported"),
                    "the message says the command is not supported: {message}"
                );
                assert!(
                    message.contains(command.name()),
                    "the message names the command: {message}"
                );
            }
            other => panic!("{} must answer not built: {other:?}", command.name()),
        }
    }
}

#[test]
fn a_secret_answer_is_redacted_in_debug() {
    let secret = "MARKER-SECRET-123";
    let answer = Answer::ok(3, ResponseData::Secret(SecretAnswer::new(secret)));

    let text = format!("{answer:?}");
    assert!(text.contains("«redacted»"), "the answer's Debug: {text}");
    assert!(
        !text.contains(secret),
        "the secret must not be in the answer's Debug: {text}"
    );

    // And the secret's own type, and the payload that holds it.
    let payload = format!("{:?}", ResponseData::Secret(SecretAnswer::new(secret)));
    assert!(!payload.contains(secret), "the payload's Debug: {payload}");
    let own = format!("{:?}", SecretAnswer::new(secret));
    assert!(!own.contains(secret), "the secret's Debug: {own}");
    assert!(own.contains("«redacted»"), "the secret's Debug: {own}");

    // The secret is **there** — a redacted `Debug` must not be a lost secret.
    match ResponseData::Secret(SecretAnswer::new(secret)) {
        ResponseData::Secret(answer) => assert_eq!(answer.expose(), secret),
        other => panic!("the secret is a secret: {other:?}"),
    }
}

#[test]
fn the_built_commands_are_the_ones_the_table_names() {
    let built = vec![
        Command::OpenTab {
            hosts: vec![],
            layout: None,
            focus: false,
            title: None,
        },
        Command::CloseTab { id: 1 },
        Command::ListTabs,
        Command::Broadcast {
            target: None,
            text: "hello".to_string(),
        },
        Command::PlayMacro {
            name: "deploy".to_string(),
            tab: Some(1),
        },
        Command::SecretPrompt {
            prompt: "Password for web-1:".to_string(),
            confirm: true,
        },
        Command::Status,
        Command::Quit,
        Command::Ping,
        // The MCP bridge's read-only commands and the confirmation.
        Command::ReadOutput {
            session: "3".to_string(),
            lines: 20,
        },
        Command::SearchOutput {
            session: "3".to_string(),
            query: "error".to_string(),
        },
        Command::ReadScreen {
            session: "3".to_string(),
        },
        Command::SendKey {
            session: "3".to_string(),
            key: "ctrl+c".to_string(),
        },
        Command::RunInSession {
            session: "3".to_string(),
            command: "ls".to_string(),
            timeout_ms: Some(5000),
        },
        Command::WaitOutput {
            session: "3".to_string(),
            pattern: Some("READY".to_string()),
            quiet_ms: Some(500),
            timeout_ms: Some(5000),
        },
        Command::ListFiles {
            session: "3".to_string(),
            path: "/tmp".to_string(),
        },
        Command::McpActivity {
            tool: "read_output".to_string(),
            session: Some("3".to_string()),
            host: None,
            phase: "start".to_string(),
            outcome: None,
            text: None,
            note: None,
        },
        Command::Confirm {
            tool: "send_input".to_string(),
            text: "ls -la\r".to_string(),
            host: "web-1".to_string(),
            reason: String::new(),
            rule: String::new(),
        },
        // Built: the window answers them.
        Command::Transfer {
            op: "ls".to_string(),
            args: vec![],
        },
        Command::Tunnel {
            op: "ls".to_string(),
            args: vec![],
        },
        Command::NewWindow,
        Command::Exec {
            host: "web-1".to_string(),
            cmd: "uptime".to_string(),
        },
    ];
    assert_eq!(
        built.len(),
        BUILT_COMMANDS.len(),
        "every built command is in this table"
    );
    for command in built {
        assert!(command.is_built(), "{} is built", command.name());
        assert!(
            command.not_built_answer(1).is_none(),
            "{} must not answer not built",
            command.name()
        );
        assert!(
            BUILT_COMMANDS.contains(&command.name()),
            "{} is in the table of the built commands",
            command.name()
        );
    }
}

#[test]
fn an_answer_round_trips_through_a_frame() {
    let answers = vec![
        Answer::ok_value(1, Value::String("pong".to_string())),
        Answer::err(2, ErrorCode::NotFound, "no such tab"),
        Answer::not_built(3, "Transfer", PHASE_TRANSFER),
        Answer::version_refused(4, 99),
    ];
    for answer in answers {
        let mut bytes = Vec::new();
        write_frame(&mut bytes, &answer, TEST_MAX).expect("the answer fits");
        let mut reader = bytes.as_slice();
        let back: Answer = read_frame(&mut reader, TEST_MAX).expect("the frame is whole");
        assert_eq!(back.id, answer.id);
        assert_eq!(back.response, answer.response);
    }
}

#[test]
fn a_secret_answer_travels_on_the_wire_and_comes_back() {
    let secret = "MARKER-SECRET-123";
    let answer = Answer::ok(9, ResponseData::Secret(SecretAnswer::new(secret)));
    let mut bytes = Vec::new();
    write_frame(&mut bytes, &answer, TEST_MAX).expect("the answer fits");

    // The bytes carry the secret — the peer asked for it and cannot use a
    // digest of it — and the **`Debug`** of the answer does not.
    assert!(
        String::from_utf8_lossy(&bytes).contains(secret),
        "the secret is on the wire"
    );
    let mut reader = bytes.as_slice();
    let back: Answer = read_frame(&mut reader, TEST_MAX).expect("the frame is whole");
    assert!(
        !format!("{back:?}").contains(secret),
        "and not in the Debug"
    );
    match back.response {
        Response::Ok(ResponseData::Secret(answer)) => assert_eq!(answer.expose(), secret),
        other => panic!("the secret came back as a secret: {other:?}"),
    }
}

#[test]
fn a_frame_over_the_bound_is_refused_on_the_way_out_too() {
    let request = Request {
        v: PROTOCOL_VERSION,
        id: 1,
        cmd: Command::Broadcast {
            target: None,
            text: "x".repeat(4096),
        },
    };
    let mut bytes = Vec::new();
    let result = write_frame(&mut bytes, &request, 1024);
    match result {
        Err(FrameError::TooLarge { length, max }) => {
            assert!(length > 1024);
            assert_eq!(max, 1024);
        }
        other => panic!("a frame over the bound must not be written: {other:?}"),
    }
    assert!(bytes.is_empty(), "nothing was written");
}
