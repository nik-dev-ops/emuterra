//! The **pump** — the two-way copier under a tunnel.
//!
//! ## What it is
//!
//! A pump copies bytes between **two streams** in **both directions** until
//! both directions are done or one of them fails. It is the piece every
//! forward is built on: the local forward (`-L`), the remote forward (`-R`)
//! and the SOCKS5 server (`-D`) all end in a pump.
//!
//! It is **pure over `AsyncRead + AsyncWrite`**: no SSH, no socket, no clock,
//! no thread and no runtime of its own. The two streams and the buffer size
//! are **arguments**, and the caller drives the returned future on whatever
//! runtime it already has.
//!
//! ## Why the traits are the crate's own
//!
//! The crate's rule is **no `tokio`, no `russh`, no GUI** in its
//! `[dependencies]`, and the rule is **checked on the real manifest** by
//! `crates/emuterra-tunnels/tests/tunnels.rs::the_crate_depends_on_the_settings_schema_and_on_nothing_else`.
//! A **dev-dependency** does not enter the product's closure — it is used by
//! the crate's **tests** and by nothing that ships — so `tokio` is a
//! **dev-dependency** of this crate (it is already in `Cargo.lock`, through
//! `russh` and `emuterra-core`, so **no package enters the lock**), and the
//! guard reads the **`[dependencies]`** section and not the
//! dev-dependencies. A guard that could not tell the two apart would fail a
//! crate that is correct.
//!
//! So the pump names **its own** [`AsyncRead`], [`AsyncWrite`] and [`Stream`]
//! traits, and the **test** adapts `tokio::io::duplex` to them. The traits are
//! the shape of `tokio`'s and of `russh`'s, on purpose: when the forward that
//! opens a real `direct-tcpip` channel arrives, the crate implements these
//! traits **for** those types — a local trait may be implemented for a
//! foreign type, and the pump does not change when it does.
//!
//! ## The four rules
//!
//! 1. **A half-close reaches the other side.** The read half of one side
//!    reaching EOF shuts the **write** half of the *other* side down, and the
//!    other direction **carries on**: a peer that closes its writing half
//!    still wants to read what we have not sent it yet.
//! 2. **An error on one side ends both**, and the outcome says **which side**
//!    failed — the side whose *read* failed, or the side whose *write*
//!    failed. The other direction is dropped, so the connection is closed
//!    rather than left half open.
//! 3. **A slow reader bounds the buffer.** The pump holds **no more than its
//!    buffer** per direction: it reads only when its buffer is empty, so a
//!    peer that never reads makes the pump hold its buffer and **not one
//!    byte more**. This is the same idea as the transfer engine's memory
//!    account (`crates/emuterra-transfer/src/engine.rs`): the bytes are taken
//!    **out** of the room before the read that fills it.
//! 4. **The callback says how many bytes are held.** It is called with the direction and the number
//!    of bytes the pump is holding for that direction at that moment — the **instrument** the bound
//!    is measured through, and not an assertion about it.
//!
//! ## The outcome
//!
//! [`PumpOutcome`] carries the two traffic counters and [`ClosedBy`]: the
//! side whose read half reached EOF **first** (the half-close that ended the
//! session), or the side that **failed** and the reason it gave.

use std::future::Future;
use std::io;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::task::Poll;

/// Which way the bytes go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Direction {
    /// From the first side to the second.
    AToB,
    /// From the second side to the first.
    BToA,
}

/// One of the two sides of a pump.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    /// The first side — the one the pump's `a` argument is.
    A,
    /// The second side — the one the pump's `b` argument is.
    B,
}

/// What ended the pump.
///
/// The three answers are three different facts, and the **failed** one is
/// kept apart from the two closed ones: a panel that says *closed* about a
/// connection that **failed** sends the person to the wrong place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClosedBy {
    /// The **read half of side A** reached EOF first: side B's write half was
    /// shut down and the other direction carried on until it ended too.
    A,
    /// The **read half of side B** reached EOF first — the mirror of [`ClosedBy::A`].
    B,
    /// A direction **failed**, and the side is the one whose read or write
    /// failed. The reason is the operating system's own sentence.
    Error {
        /// The side that failed.
        side: Side,
        /// Why it failed.
        reason: String,
    },
}

/// What a pump did.
///
/// The two counters are the **traffic** and the [`ClosedBy`] is **why it
/// stopped**.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PumpOutcome {
    /// The bytes carried from side A to side B.
    pub a_to_b: u64,
    /// The bytes carried from side B to side A.
    pub b_to_a: u64,
    /// What ended the pump.
    pub closed_by: ClosedBy,
}

impl PumpOutcome {
    /// The traffic of both directions together.
    pub fn total(&self) -> u64 {
        self.a_to_b + self.b_to_a
    }
}

/// The **read half** of a stream.
///
/// The crate's own trait, and not `tokio`'s: the crate has no `tokio` in its
/// `[dependencies]` (see the module's header), and a trait the crate owns may
/// be implemented for a foreign type later — which is how the real SSH
/// channel will be pumped without the pump changing.
pub trait AsyncRead {
    /// Read into `buf` and answer the number of bytes read.
    ///
    /// **Zero means EOF** — the peer closed its writing half — and not an
    /// error: the pump turns it into the half-close the other side sees.
    fn read<'a>(
        &'a mut self,
        buf: &'a mut [u8],
    ) -> impl Future<Output = io::Result<usize>> + Send + 'a;
}

/// The **write half** of a stream.
pub trait AsyncWrite {
    /// Write `buf` and answer the number of bytes written.
    ///
    /// **Zero is a fault** and not an EOF: a write half that accepts nothing
    /// while the pump still has bytes is a broken connection, and the pump
    /// says so instead of spinning on it.
    fn write<'a>(
        &'a mut self,
        buf: &'a [u8],
    ) -> impl Future<Output = io::Result<usize>> + Send + 'a;

    /// Shut the write half down: the peer sees **EOF** and may still send.
    ///
    /// This is the half-close, and it is the reason the trait has it: a
    /// tunnel that closes **both** halves when one of them ends takes the
    /// other direction with it.
    fn shutdown_write<'a>(&'a mut self) -> impl Future<Output = io::Result<()>> + Send + 'a;
}

/// A stream that can be **split** into a reader and a writer.
///
/// The split is what lets the two directions run at once: the reader of one
/// side and the writer of the other are owned by **different** futures, so
/// neither has to borrow the same stream mutably.
pub trait Stream: Send {
    /// The read half.
    type Reader: AsyncRead + Send;
    /// The write half.
    type Writer: AsyncWrite + Send;

    /// Split the stream into its two halves.
    fn split(self) -> (Self::Reader, Self::Writer);
}

/// Copy bytes between two streams in both directions.
///
/// The pump ends when **both** directions are done (each side's read half
/// reached EOF) or when **either** direction fails. The bytes are copied
/// through a **bounded** buffer of `buffer` bytes **per direction**: the
/// pump reads only when its buffer is empty, so a peer that never reads
/// makes it hold its buffer and not one byte more.
///
/// The `on_bytes` callback is called with the direction and the number of
/// bytes the pump is **holding** for it — the instrument the bound is
/// measured through. The traffic is in the outcome.
pub async fn pump<A, B, F>(a: A, b: B, buffer: usize, on_bytes: F) -> PumpOutcome
where
    A: Stream,
    B: Stream,
    F: FnMut(Direction, usize) + Send,
{
    // A pump that holds nothing cannot move a byte, so a buffer of zero is
    // one byte and not a refusal: the caller asked for a bound and not for an
    // error, and the bound it asked for is the only number that matters.
    let buffer = buffer.max(1);

    let (a_reader, a_writer) = a.split();
    let (b_reader, b_writer) = b.split();
    let callback = Arc::new(Mutex::new(on_bytes));

    let to_b = drive(
        a_reader,
        b_writer,
        Direction::AToB,
        buffer,
        Arc::clone(&callback),
    );
    let to_a = drive(
        b_reader,
        a_writer,
        Direction::BToA,
        buffer,
        Arc::clone(&callback),
    );

    let mut to_b = Box::pin(to_b);
    let mut to_a = Box::pin(to_a);
    let mut end_b: Option<DirEnd> = None;
    let mut end_a: Option<DirEnd> = None;
    // Which side's read half reached EOF **first** — the half-close that
    // ended the session. An **atomic** and not a `Cell`: the pump's future is
    // handed to a runtime that may move it between threads, and a `Cell` is
    // not `Sync`.
    let first_eof = AtomicU8::new(0);

    let (end_b, end_a) = std::future::poll_fn(|cx| {
        if end_b.is_none() {
            if let Poll::Ready(v) = to_b.as_mut().poll(cx) {
                if v.is_eof() {
                    // `compare_exchange` and not a plain store: the first EOF
                    // is the one that counts, and two directions may reach
                    // their EOF in the same poll.
                    let _ = first_eof.compare_exchange(0, 1, Ordering::SeqCst, Ordering::SeqCst);
                }
                end_b = Some(v);
            }
        }
        if end_a.is_none() {
            if let Poll::Ready(v) = to_a.as_mut().poll(cx) {
                if v.is_eof() {
                    let _ = first_eof.compare_exchange(0, 2, Ordering::SeqCst, Ordering::SeqCst);
                }
                end_a = Some(v);
            }
        }
        // An error on either side ends the pump: the other direction is
        // dropped, so the connection is closed and not left half open.
        if end_b.as_ref().is_some_and(DirEnd::is_failed)
            || end_a.as_ref().is_some_and(DirEnd::is_failed)
        {
            return Poll::Ready((end_b.clone(), end_a.clone()));
        }
        if end_b.is_some() && end_a.is_some() {
            return Poll::Ready((end_b.clone(), end_a.clone()));
        }
        Poll::Pending
    })
    .await;

    let carried_b = end_b.as_ref().map(DirEnd::carried).unwrap_or(0);
    let carried_a = end_a.as_ref().map(DirEnd::carried).unwrap_or(0);

    let failed = end_b
        .as_ref()
        .filter(|e| e.is_failed())
        .or_else(|| end_a.as_ref().filter(|e| e.is_failed()));
    let closed_by = match failed {
        Some(DirEnd::Failed { side, reason, .. }) => ClosedBy::Error {
            side: *side,
            reason: reason.clone(),
        },
        _ => match first_eof.load(Ordering::SeqCst) {
            2 => ClosedBy::B,
            // `A` is the answer when nothing recorded an EOF first, and the
            // pump only ends without one when a direction failed — which the
            // arm above has already answered.
            _ => ClosedBy::A,
        },
    };

    PumpOutcome {
        a_to_b: carried_b,
        b_to_a: carried_a,
        closed_by,
    }
}

/// How one direction ended.
#[derive(Debug, Clone)]
enum DirEnd {
    /// The read half reached EOF: the other side's write half was shut down.
    Eof { carried: u64 },
    /// The direction failed.
    Failed {
        side: Side,
        reason: String,
        carried: u64,
    },
}

impl DirEnd {
    fn is_eof(&self) -> bool {
        matches!(self, DirEnd::Eof { .. })
    }

    fn is_failed(&self) -> bool {
        matches!(self, DirEnd::Failed { .. })
    }

    fn carried(&self) -> u64 {
        match self {
            DirEnd::Eof { carried } => *carried,
            DirEnd::Failed { carried, .. } => *carried,
        }
    }
}

/// One direction: read from the source, write to the destination.
async fn drive<R, W, F>(
    mut reader: R,
    mut writer: W,
    direction: Direction,
    buffer: usize,
    callback: Arc<Mutex<F>>,
) -> DirEnd
where
    R: AsyncRead + Send,
    W: AsyncWrite + Send,
    F: FnMut(Direction, usize) + Send,
{
    let mut buf = vec![0u8; buffer];
    // The bytes the pump is holding: read from the source, not yet written.
    let mut held: usize = 0;
    let mut carried: u64 = 0;

    loop {
        if held == 0 {
            // The buffer is empty: read into it. **Only** when it is empty —
            // this is the whole of the bound.
            match reader.read(&mut buf).await {
                Ok(0) => {
                    // EOF: the half-close reaches the other side.
                    if let Err(e) = writer.shutdown_write().await {
                        return DirEnd::Failed {
                            side: write_side(direction),
                            reason: e.to_string(),
                            carried,
                        };
                    }
                    report(&callback, direction, 0);
                    return DirEnd::Eof { carried };
                }
                Ok(n) => {
                    held = n;
                    report(&callback, direction, held);
                }
                Err(e) => {
                    return DirEnd::Failed {
                        side: read_side(direction),
                        reason: e.to_string(),
                        carried,
                    }
                }
            }
        } else {
            match writer.write(&buf[..held]).await {
                Ok(0) => {
                    return DirEnd::Failed {
                        side: write_side(direction),
                        reason: "the write half accepted no bytes".to_string(),
                        carried,
                    }
                }
                Ok(n) => {
                    carried += n as u64;
                    // The written bytes leave the buffer; the rest stays at
                    // the front of it.
                    buf.copy_within(n..held, 0);
                    held -= n;
                    report(&callback, direction, held);
                }
                Err(e) => {
                    return DirEnd::Failed {
                        side: write_side(direction),
                        reason: e.to_string(),
                        carried,
                    }
                }
            }
        }
    }
}

/// The side a direction **reads** from.
fn read_side(direction: Direction) -> Side {
    match direction {
        Direction::AToB => Side::A,
        Direction::BToA => Side::B,
    }
}

/// The side a direction **writes** to.
fn write_side(direction: Direction) -> Side {
    match direction {
        Direction::AToB => Side::B,
        Direction::BToA => Side::A,
    }
}

/// Tell the caller how many bytes the pump is holding.
///
/// The mutex is held for the call and for nothing else: a callback that
/// blocked would block the pump, and the callback is the caller's own.
fn report<F: FnMut(Direction, usize)>(callback: &Mutex<F>, direction: Direction, held: usize) {
    // A callback that panicked leaves the mutex poisoned; the pump carries on
    // rather than turning one panic into a failed tunnel.
    let mut guard = callback.lock().unwrap_or_else(|e| e.into_inner());
    guard(direction, held);
}
