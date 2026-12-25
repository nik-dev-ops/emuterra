//! The client: the other end of the transport.
//!
//! # What a call is
//!
//! A call is **one connection, one request, one answer**. The connection is
//! opened, the request is written, the answer is read and the connection is
//! closed. That is not an accident of the implementation: the protocol
//! carries one request per connection, so a call that opened a connection and
//! kept it would have to decide when to close it, and a call that reused a
//! connection would have to know that the peer had not answered yet.
//!
//! # What a retry is
//!
//! A retry is **the same request, with the same id**, sent again. The id is
//! what makes it safe: the server's dedup table answers it with the answer it
//! gave the first time, so a request that is sent twice **acts once**. The id
//! is therefore chosen **once per call** and kept across the retries of that
//! call — a retry that drew a new id would be a second act wearing a retry's
//! clothes.
//!
//! # The timeout
//!
//! The timeout is a **deadline on the answer**, not a sleep before the call:
//! a server that does not answer must not make the command hang, and the
//! failure is a **sentence** ("the window at … did not answer within 2000
//! ms") rather than a number the person has to interpret.

use std::io;
use std::time::Duration;

use crate::endpoint::Endpoint;
use crate::error::IpcError;
use crate::platform;
use crate::protocol::{
    read_frame, write_frame, Answer, Command, FrameError, Request, PROTOCOL_VERSION,
};

/// A client of the IPC endpoint.
#[derive(Debug)]
pub struct Client {
    endpoint: Endpoint,
    timeout: Duration,
    retries: u32,
    max_message: u64,
    next_id: u64,
}

impl Client {
    /// A client that talks to `endpoint`.
    ///
    /// `timeout` is `cli.ipc_timeout_ms`, `retries` is `cli.ipc_retries` (the
    /// number of **extra** attempts, so `0` means one attempt and no more),
    /// and `max_message` is the bound on one frame
    /// (`cli.ipc_max_message_bytes`) — the client holds the same bound the
    /// server does, so a server that sends a frame over it is refused
    /// instead of believed.
    pub fn new(endpoint: Endpoint, timeout: Duration, retries: u32, max_message: u64) -> Self {
        Client {
            endpoint,
            timeout,
            retries,
            max_message,
            next_id: 1,
        }
    }

    /// The endpoint the client talks to.
    pub fn endpoint(&self) -> &Endpoint {
        &self.endpoint
    }

    /// The next id this client would use.
    ///
    /// The ids start at **one**: an id of zero is a valid id, but a request
    /// that has never been sent should not look like one that has.
    pub fn next_id(&self) -> u64 {
        self.next_id
    }

    /// Sends a command and waits for the answer.
    pub fn call(&mut self, command: Command) -> Result<Answer, IpcError> {
        let id = self.next_id;
        self.next_id += 1;
        self.call_with_id(id, command)
    }

    /// Sends a command **with an id of the caller's choosing**.
    ///
    /// The id is the request's identity, and sending the same id twice is
    /// how a retry is made safe: the server answers the second one from its
    /// dedup table and the command acts once.
    pub fn call_with_id(&mut self, id: u64, command: Command) -> Result<Answer, IpcError> {
        let timeout = if command.is_long() {
            command.timeout_bound()
        } else {
            self.timeout
        };
        let request = Request {
            v: PROTOCOL_VERSION,
            id,
            cmd: command,
        };
        let mut last: Option<IpcError> = None;
        for _ in 0..=self.retries {
            match self.attempt(&request, timeout) {
                Ok(answer) => return Ok(answer),
                Err(e) => last = Some(e),
            }
        }
        Err(last
            .unwrap_or_else(|| IpcError::Other("the call was not attempted at all".to_string())))
    }

    /// One attempt: connect, write, read, check.
    fn attempt(&self, request: &Request, timeout: Duration) -> Result<Answer, IpcError> {
        let mut stream = platform::connect(&self.endpoint, timeout)?;
        write_frame(&mut stream, request, self.max_message)?;
        let answer: Answer = read_frame(&mut stream, self.max_message)
            .map_err(|e| self.map_frame_error(e, timeout))?;
        if answer.id != request.id {
            return Err(IpcError::Mismatch {
                expected: request.id,
                got: answer.id,
            });
        }
        Ok(answer)
    }

    /// The frame error as a transport error.
    ///
    /// A **timeout** is the one that is translated: the protocol cannot tell
    /// a deadline from a broken stream, and the deadline is the fact the
    /// caller can act on.
    fn map_frame_error(&self, error: FrameError, timeout: Duration) -> IpcError {
        match error {
            FrameError::Io(e) => self.map_io(e, timeout),
            other => IpcError::Frame(other),
        }
    }

    /// The system error as a transport error.
    pub(crate) fn map_io(&self, error: io::Error, timeout: Duration) -> IpcError {
        if matches!(
            error.kind(),
            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
        ) {
            IpcError::Timeout {
                endpoint: self.endpoint.describe(),
                waited: timeout,
            }
        } else {
            IpcError::Io(error)
        }
    }
}
