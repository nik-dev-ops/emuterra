//! The **JSON-RPC 2.0 framing** of the MCP server, over stdio.
//!
//! "The MCP server is `emt mcp --stdio`, and it reaches the window over
//! the IPC protocol. JSON-RPC 2.0 over stdio, because stdio opens no port
//! (R31)."
//!
//! ## The revision this build advertises
//!
//! The MCP specification's own **versioning** page says: This build advertises
//! **that** revision, and the URLs of the two pages it was read from are beside
//! this sentence:
//!
//! * the versioning page — <https://spec.modelcontextprotocol.io/>;
//! * The lifecycle page of that revision.
//!
//! **Why it is a constant and not a setting:** A person's `settings.toml`
//! cannot move it, because a peer that speaks another version has to be
//! **answered**, not accommodated.
//!
//! ## The framing
//!
//! One **JSON object per line** — the stdio transport's own rule. The MCP
//! specification describes the stdio transport as newline-delimited JSON-RPC:
//! each message is a single line, and a message never contains a raw newline.
//! So the reader reads a line, the writer writes a line, and a message that
//! does not fit on a line is not a message.
//!
//! **Why a line and not the IPC's length-prefixed frame:** the two transports
//! have two different peers. The IPC speaks to a program of ours, and a length
//! prefix is the cheaper framing for a binary protocol. The MCP speaks to
//! **another program's** client, and that client writes newline-delimited JSON
//! — a length prefix would be a private dialect that no other client speaks.
//!
//! ## The four shapes
//!
//! * a **request** — a `method` and an `id`;
//! * a **notification** — a `method` and **no** `id`, and the server answers
//!   **nothing** (the MCP lifecycle's `notifications/initialized` is one);
//! * a **response** — an `id` and a `result`;
//! * an **error** — an `id` and an `error`.
//!
//! The `id` is the request's identity and it is echoed back verbatim, so a
//! client with three calls in flight can tell the answers apart.

use std::io::{self, BufRead, Write};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The JSON-RPC version every message of this protocol carries.
pub const JSONRPC_VERSION: &str = "2.0";

/// The **MCP protocol revision** this build advertises.
///
/// The revision the specification names on the day.
pub const PROTOCOL_REVISION: &str = "2025-06-18";

/// The URL of the specification's versioning page, beside the revision.
pub const PROTOCOL_SPEC_URL: &str = "https://spec.modelcontextprotocol.io/";

/// The URL of the revision's own lifecycle page, beside the revision.
pub const PROTOCOL_LIFECYCLE_URL: &str =
    "https://modelcontextprotocol.io/specification/2025-06-18/basic/lifecycle";

/// The name this server gives itself in the handshake.
pub const SERVER_NAME: &str = "emuterra";

/// The JSON-RPC **parse error** — the body is not JSON.
pub const ERROR_PARSE: i64 = -32700;

/// The JSON-RPC **invalid request** — the body is JSON but not a request.
pub const ERROR_INVALID_REQUEST: i64 = -32600;

/// The JSON-RPC **method not found** — this server does not answer that.
pub const ERROR_METHOD_NOT_FOUND: i64 = -32601;

/// The JSON-RPC **invalid params** — the arguments do not fit the method.
pub const ERROR_INVALID_PARAMS: i64 = -32602;

/// The JSON-RPC **internal error** — the server failed.
pub const ERROR_INTERNAL: i64 = -32603;

/// The largest request body the listener reads, in bytes — and the largest
/// stdio frame, in bytes (one shared constant, SEC-B-7).
///
/// A **protocol limit** and not a setting: the JSON-RPC messages the MCP
/// specification defines are small, and a body bigger than this is not a
/// message — it is something else, and the transport refuses it before it
/// is held in memory.
pub const MAX_BODY_BYTES: usize = 1024 * 1024;

/// The **refusal** code — the server understood the request and said no.
///
/// A refusal is not a protocol error: the request was well formed, and the
/// answer is "no". JSON-RPC reserves the range **-32000 … -32099** for
/// implementation-defined server errors, and a permission gate that says no
/// is exactly one of them.
pub const ERROR_REFUSED: i64 = -32000;

/// A **request** — or a notification, when it carries no `id`.
#[derive(Debug, Clone, Deserialize)]
pub struct Request {
    /// The JSON-RPC version. A message that names another one is refused.
    #[serde(default)]
    pub jsonrpc: String,
    /// The request's identity. `None` makes it a **notification**.
    #[serde(default)]
    pub id: Option<Value>,
    /// The method's name.
    pub method: String,
    /// The method's arguments. `None` and `{}` are the same thing here.
    #[serde(default)]
    pub params: Option<Value>,
}

impl Request {
    /// Whether the message is a **notification** — a request with no `id`.
    ///
    /// A notification is **never answered**, not even with an error: the
    /// JSON-RPC rule is that a notification has no answer at all.
    pub fn is_notification(&self) -> bool {
        self.id.is_none()
    }

    /// The `id`, or JSON `null` when there is none.
    ///
    /// An error that belongs to a message whose `id` could not be read is
    /// answered with `null`, which is what the JSON-RPC rule says.
    pub fn id_or_null(&self) -> Value {
        self.id.clone().unwrap_or(Value::Null)
    }

    /// The parameters, or an empty object when there are none.
    pub fn params_or_empty(&self) -> Value {
        self.params
            .clone()
            .unwrap_or_else(|| Value::Object(Default::default()))
    }
}

/// A **successful answer**.
#[derive(Debug, Clone, Serialize)]
pub struct Response {
    /// The JSON-RPC version.
    pub jsonrpc: &'static str,
    /// The `id` of the request this answers.
    pub id: Value,
    /// The result.
    pub result: Value,
}

impl Response {
    /// An answer to `id`.
    pub fn new(id: Value, result: Value) -> Response {
        Response {
            jsonrpc: JSONRPC_VERSION,
            id,
            result,
        }
    }
}

/// An **error answer**.
#[derive(Debug, Clone, Serialize)]
pub struct ErrorResponse {
    /// The JSON-RPC version.
    pub jsonrpc: &'static str,
    /// The `id` of the request this answers.
    pub id: Value,
    /// The error.
    pub error: ErrorBody,
}

impl ErrorResponse {
    /// An error to `id`.
    pub fn new(id: Value, code: i64, message: impl Into<String>) -> ErrorResponse {
        ErrorResponse {
            jsonrpc: JSONRPC_VERSION,
            id,
            error: ErrorBody {
                code,
                message: message.into(),
            },
        }
    }
}

/// The **error** of an error answer.
#[derive(Debug, Clone, Serialize)]
pub struct ErrorBody {
    /// The JSON-RPC code.
    pub code: i64,
    /// The message — for a person, and never a secret.
    pub message: String,
}

/// The **outcome** of one bounded line read.
#[derive(Debug)]
pub(crate) enum BoundedLine {
    /// One line, its own line ending included, at most `limit + 1` bytes
    /// held (the content is at most `limit` bytes).
    Line(String),
    /// The line was longer than the limit. `resynced` is true when the reader
    /// reached the next newline (so the stream can continue), false when the
    /// stream ended first or the caller asked not to drain; `held` is the most
    /// bytes the buffer held.
    TooLong {
        resynced: bool,
        #[allow(dead_code, reason = "the held count proves the bound in the unit test")]
        held: usize,
    },
    /// The stream ended between lines.
    Eof,
}

/// **Reads one line with a byte limit**, holding at most `limit + 1` bytes
/// (SEC-B-7).
///
/// An over-long line is not accumulated: the reader takes at most
/// `limit + 1` bytes, then **drains** the rest of the line through the next
/// newline in bounded chunks so the stream can resynchronise.
pub(crate) fn read_line_bounded<R: BufRead>(
    reader: &mut R,
    limit: usize,
    resync: bool,
) -> io::Result<BoundedLine> {
    let cap = limit.saturating_add(1);
    let mut buf: Vec<u8> = Vec::new();
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            if buf.is_empty() {
                return Ok(BoundedLine::Eof);
            }
            if buf.len() > limit {
                return Ok(BoundedLine::TooLong {
                    resynced: false,
                    held: buf.len(),
                });
            }
            let text = String::from_utf8(buf)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
            return Ok(BoundedLine::Line(text));
        }
        let room = cap.saturating_sub(buf.len());
        if let Some(pos) = available.iter().position(|&byte| byte == b'\n') {
            if pos < room {
                buf.extend_from_slice(&available[..=pos]);
                reader.consume(pos + 1);
                if pos > limit {
                    return Ok(BoundedLine::TooLong {
                        resynced: true,
                        held: buf.len(),
                    });
                }
                let text = String::from_utf8(buf)
                    .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
                return Ok(BoundedLine::Line(text));
            }
            // The newline is beyond the room: take what fits and (for a
            // stream that must resynchronise) drain the rest of the line.
            if room > 0 {
                buf.extend_from_slice(&available[..room]);
                reader.consume(room);
            }
            let resynced = if resync {
                drain_until_newline(reader)?
            } else {
                false
            };
            return Ok(BoundedLine::TooLong {
                resynced,
                held: buf.len(),
            });
        }
        if available.len() <= room {
            buf.extend_from_slice(available);
            let len = available.len();
            reader.consume(len);
            if buf.len() > limit {
                let resynced = if resync {
                    drain_until_newline(reader)?
                } else {
                    false
                };
                return Ok(BoundedLine::TooLong {
                    resynced,
                    held: buf.len(),
                });
            }
        } else {
            if room > 0 {
                buf.extend_from_slice(&available[..room]);
                reader.consume(room);
            }
            let resynced = if resync {
                drain_until_newline(reader)?
            } else {
                false
            };
            return Ok(BoundedLine::TooLong {
                resynced,
                held: buf.len(),
            });
        }
    }
}

/// Discards the rest of an over-long line in bounded chunks. `Ok(true)` when
/// a newline was found, `Ok(false)` when the stream ended first.
fn drain_until_newline<R: BufRead>(reader: &mut R) -> io::Result<bool> {
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            return Ok(false);
        }
        if let Some(pos) = available.iter().position(|&byte| byte == b'\n') {
            reader.consume(pos + 1);
            return Ok(true);
        }
        let len = available.len();
        reader.consume(len);
    }
}

/// What one **frame read** produced.
#[derive(Debug, PartialEq, Eq)]
pub enum FrameRead {
    /// A complete frame (its line ending removed).
    Frame(String),
    /// An over-long line, **resynchronised at the next newline**: the server
    /// answers a JSON-RPC parse error and keeps serving.
    TooLong,
    /// An over-long line that ended the stream before a newline: the stream
    /// cannot be resynchronised and the session ends with an error.
    TooLongEof,
}

/// **Reads one frame** — one line — from the reader, with a bound.
///
/// `Ok(None)` is the end of the stream: there is nothing more to answer.
/// Blank lines are **skipped**, because a client that writes a newline after
/// its last message is a client that is not broken.
///
/// A line longer than [`MAX_BODY_BYTES`] is refused (SEC-B-7): the reader
/// holds at most `MAX_BODY_BYTES + 1` bytes, drains the rest of the line to
/// resynchronise, and reports [`FrameRead::TooLong`] (or
/// [`FrameRead::TooLongEof`] when the stream ends before a newline).
///
/// The line is trimmed of its **own** line ending only (`\r` and `\n`): a
/// frame's content is never trimmed, because a JSON body may begin or end
/// with a space that the peer meant.
pub fn read_frame<R: BufRead>(reader: &mut R) -> io::Result<Option<FrameRead>> {
    loop {
        match read_line_bounded(reader, MAX_BODY_BYTES, true)? {
            BoundedLine::Eof => return Ok(None),
            BoundedLine::TooLong { resynced, .. } => {
                return Ok(Some(if resynced {
                    FrameRead::TooLong
                } else {
                    FrameRead::TooLongEof
                }));
            }
            BoundedLine::Line(line) => {
                let frame = line.trim_end_matches(['\r', '\n']);
                if frame.is_empty() {
                    continue;
                }
                return Ok(Some(FrameRead::Frame(frame.to_string())));
            }
        }
    }
}

/// **Writes one frame** — one line — to the writer.
///
/// The line is written **with** its newline, because the frame on the wire is
/// a line and a line without its newline is half a line. The writer is
/// flushed, because the peer is waiting for this answer and a buffered answer
/// is an answer that arrives late.
pub fn write_frame<W: Write>(writer: &mut W, frame: &str) -> io::Result<()> {
    writer.write_all(frame.as_bytes())?;
    writer.write_all(b"\n")?;
    writer.flush()
}

/// **The line** a message is written as.
///
/// A message that cannot be written is a **server error** and not a panic: a
/// peer that gets a broken frame learns something, and a server that dies
/// learns nothing.
pub fn to_frame<T: Serialize>(message: &T) -> String {
    serde_json::to_string(message).unwrap_or_else(|error| {
        format!(
            "{{\"jsonrpc\":\"{JSONRPC_VERSION}\",\"id\":null,\"error\":{{\"code\":{ERROR_INTERNAL},\
             \"message\":\"the answer could not be written: {error}\"}}}}"
        )
    })
}

/// The **answer** — a result or an error, as one thing.
#[derive(Debug, Clone, Serialize)]
#[serde(untagged)]
pub enum Answer {
    /// The call succeeded.
    Result(Response),
    /// The call failed.
    Error(ErrorResponse),
}

impl Answer {
    /// The line this answer is written as.
    pub fn to_frame(&self) -> String {
        to_frame(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    /// Emits `line_bytes` copies of `a` and then `tail`, without allocating
    /// the line (SEC-B-7: the 64 MiB hostile line is generated).
    struct Generated {
        line_left: usize,
        tail: Vec<u8>,
        tail_at: usize,
    }

    impl Read for Generated {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if buf.is_empty() {
                return Ok(0);
            }
            if self.line_left > 0 {
                let n = buf.len().min(self.line_left);
                buf[..n].fill(b'a');
                self.line_left -= n;
                return Ok(n);
            }
            let left = &self.tail[self.tail_at..];
            let n = buf.len().min(left.len());
            buf[..n].copy_from_slice(&left[..n]);
            self.tail_at += n;
            Ok(n)
        }
    }

    fn generated(line_bytes: usize, tail: &[u8]) -> std::io::BufReader<Generated> {
        std::io::BufReader::with_capacity(
            4096,
            Generated {
                line_left: line_bytes,
                tail: tail.to_vec(),
                tail_at: 0,
            },
        )
    }

    #[test]
    fn an_over_long_line_holds_at_most_the_limit_plus_one_bytes() {
        let limit = MAX_BODY_BYTES;
        let mut reader = generated(64 * 1024 * 1024, &[]);
        match read_line_bounded(&mut reader, limit, true).expect("the line is read") {
            BoundedLine::TooLong { resynced, held } => {
                assert!(!resynced, "the stream ended before a newline");
                assert_eq!(held, limit + 1, "the buffer never held more than limit + 1");
            }
            other => panic!("the 64 MiB line is too long: {other:?}"),
        }
    }

    #[test]
    fn an_over_long_line_resynchronises_at_the_next_newline() {
        let limit = MAX_HEAD_BYTES_TEST;
        let mut reader = generated(64 * 1024 * 1024, b"\nnext\n");
        match read_line_bounded(&mut reader, limit, true).expect("the line is read") {
            BoundedLine::TooLong { resynced, held } => {
                assert!(resynced, "the newline was found and consumed");
                assert_eq!(held, limit + 1, "the buffer never held more than limit + 1");
            }
            other => panic!("the 64 MiB line is too long: {other:?}"),
        }
        match read_line_bounded(&mut reader, 16, true).expect("the next line is read") {
            BoundedLine::Line(line) => {
                assert_eq!(line, "next\n", "the stream continues at the next line")
            }
            other => panic!("the next line is read: {other:?}"),
        }
    }

    const MAX_HEAD_BYTES_TEST: usize = 64 * 1024;

    #[test]
    fn read_frame_reports_an_over_long_line_as_too_long() {
        let mut reader = generated(MAX_BODY_BYTES + 1, b"\n");
        assert_eq!(
            read_frame(&mut reader).expect("the frame is read"),
            Some(FrameRead::TooLong),
            "a line one byte over the bound is refused and resynchronised"
        );
        let mut reader = generated(MAX_BODY_BYTES + 1, &[]);
        assert_eq!(
            read_frame(&mut reader).expect("the frame is read"),
            Some(FrameRead::TooLongEof),
            "a line over the bound with no newline ends the stream"
        );
    }
}
