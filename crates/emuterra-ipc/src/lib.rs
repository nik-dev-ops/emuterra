//! `emuterra-ipc` — the **protocol** Emuterra's window and its command line
//! speak to each other.
//!
//! # Why a crate of its own
//!
//! So the protocol has to be a crate the **default** CLI build can depend on,
//! and that crate must not drag the secret store in with it.
//!
//! The crate depends on `serde` and `serde_json` — **both already in
//! `Cargo.lock`** — so the only thing that enters any closure is the crate
//! itself. "the only package that enters any closure is the crate itself".
//!
//! # What is in here, and what is not
//!
//! * [`protocol`] — the frame, the request, the command, the answer.
//! * [`server`] — the accept loop, the peer check and the dedup table.
//! * [`client`] — the timeout and the retries.
//! * [`endpoint`] — where the window and the command line meet.
//! * [`instance`] — the single-instance lock.
//! * [`unix`] / [`windows`] — the two platforms' sockets and pipes.
//!
//! The split is the point of the crate's shape: the protocol is **pure** —
//! no socket, no thread, no clock — so it can be tested exactly, and the
//! transport that carries it can be tested on a real socket. A protocol that
//! owns its transport is a protocol whose tests need a network.
//!
//! # The three rules of the protocol
//!
//! 1. The length is checked **before** the body is read, so a client cannot
//!    make the window allocate what it says it will send.
//! 2. An unknown protocol version is **answered**, not dropped, and the
//!    answer names the versions this build speaks.
//! 3. A request carries an `id`, so a retry is answered from the server's
//!    dedup table and does not act twice.
//!
//! # The three rules of the transport
//!
//! 1. The socket is `0600` (or, on Windows, a pipe whose name carries the
//!    user's SID and whose descriptor grants that SID and nobody else).
//! 2. **Every connection's peer is checked** — `SO_PEERCRED` on Linux,
//!    `getpeereid` elsewhere, the client's SID on Windows. A peer that is not
//!    this user is not answered.
//! 3. A stale socket file is removed **only after a connect to it has
//!    failed**: a file that is there because a window crashed is not the same
//!    fact as a file that is there because a window is running.
//!
//! # Two rules of the server
//!
//! 4. **Each connection is answered on its own thread.** The accept loop
//!    accepts and hands the connection to a worker, because the window's
//!    handler waits — for the window, for a person, for a masked panel — and
//!    a handler that ran on the accept thread held every other client for as
//!    long as the person took.
//! 5. **The dedup table is in-flight aware.** The id is claimed **before**
//!    the handler runs, and a second connection with the same id **waits for
//!    the first's answer** instead of acting again — the client's retry
//!    reuses the id, so this is the difference between one tab and two.
//!
//! See [`protocol`] and [`server`] for the details and for the reasons.

pub mod audit;
pub mod client;
pub mod endpoint;
pub mod error;
pub mod instance;
pub mod protocol;
pub mod server;

// The two platform halves. The `unsafe` they need — `getsockopt(SO_PEERCRED)`
// and `getpeereid` on Unix, the pipe, the token and the SID on Windows — is
// **allowed here and only here**, and every block inside carries a `//
// SAFETY:` comment saying why it is sound.
#[cfg(unix)]
#[allow(unsafe_code)]
pub mod unix;
#[cfg(unix)]
pub use unix as platform;

#[cfg(windows)]
#[allow(unsafe_code)]
pub mod windows;
#[cfg(windows)]
pub use windows as platform;

pub use client::Client;
pub use endpoint::{namespace, Endpoint, NAMESPACE_ENV};
pub use error::IpcError;
pub use instance::{holder_is_alive, holder_pid, InstanceLock};
pub use protocol::{
    read_frame, unique_request_id, write_frame, Answer, Command, ErrorCode, FrameError, Request,
    Response, ResponseData, SecretAnswer, BUILT_COMMANDS, LENGTH_PREFIX_BYTES,
    LONG_COMMAND_TIMEOUT, LONG_WAIT_TIMEOUT, PHASE_PARALLEL, PHASE_TRANSFER, PHASE_UNKNOWN,
    PROTOCOL_VERSION, RESERVED_COMMANDS, SECRET_PROMPT_TIMEOUT, SUPPORTED_VERSIONS,
};
pub use server::{peer_allowed, Claim, ClaimGuard, Dedup, Server, DEFAULT_WORKERS};
