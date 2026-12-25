//! The **write queue** — the bounded, cancellable path from the window's
//! thread to the device.
//!
//! # Why this exists
//!
//! A serial line has **no end** and no guarantee that the other end is
//! listening. A device that stopped taking output — a cable to a machine that
//! is gone, a board whose driver stopped draining the port, a peer that sent
//! `XOFF` and never sent `XON` — fills the driver's transmit buffer, and the
//! **write that fills it waits**. On Windows a `COM` port's write timeout of
//! zero means *no total timeout at all* (the `COMMTIMEOUTS` contract), so the
//! wait is as long as the device says it is.
//!
//! The window's frame loop is the thread that asks. A write that waits there
//! is a **frozen window**: no redraw, no tab switch, no disconnect.
//!
//! So the output goes through this queue: the caller **hands the bytes over
//! and returns**, and a **worker thread** of its own does the waiting.
//!
//! # The three rules of the queue
//!
//! 1. **It is bounded.** The queue holds at most a fixed number of bytes. A
//!    caller that offers more than the queue can take is told so — the answer
//!    is [`QueueError::Full`], which a port turns into the I/O error
//!    `WouldBlock` — and **nothing is silently dropped**: the bytes the
//!    caller keeps are the bytes it still holds.
//! 2. **It is cancellable.** [`WriteQueue::close`] stops the queue at once:
//!    no new bytes are taken, and the worker leaves as soon as the write it
//!    is in returns. The worker's write is bounded by the device's own write
//!    timeout, so the cancellation is bounded too.
//! 3. **It accounts for every byte.** The queue answers how many bytes it
//!    took, how many are still waiting, and — when the writer failed — the
//!    reason it gave. A queue that lost bytes without saying so is a queue a
//!    person trusts wrongly.

use std::collections::VecDeque;
use std::fmt;
use std::io::{self, Write};
use std::sync::{Arc, Condvar, Mutex};

/// The lock of a mutex, taking a poisoned mutex's contents with it: one panic in
/// a holder must not take the write queue down for every other user.
fn lock_ignoring_poison<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// The queue's **default capacity**, in bytes.
///
/// Sixty-four kibibytes: enough for a screenful of output typed at once, and
/// small enough that a device that never takes a byte cannot make the program
/// grow without bound.
pub const DEFAULT_CAPACITY: usize = 64 * 1024;

/// Why a write was **not** taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueueError {
    /// The queue is full: the device is not taking output at this moment.
    ///
    /// The bytes were **not** taken and are still the caller's.
    Full,
    /// The queue is closed: the writer has gone, or the queue was cancelled.
    Closed,
    /// The writer failed, with the reason it gave.
    Failed(String),
}

impl QueueError {
    /// The error as an **I/O** error, so a port can hand it to a caller that
    /// speaks `io`.
    ///
    /// `WouldBlock` is the honest kind for [`QueueError::Full`]: the device
    /// is busy, not broken, and a caller that reads the kind can wait for
    /// another moment instead of closing the port.
    pub fn io_error(&self) -> io::Error {
        match self {
            QueueError::Full => io::Error::new(
                io::ErrorKind::WouldBlock,
                "the device is not accepting output",
            ),
            QueueError::Closed => {
                io::Error::new(io::ErrorKind::BrokenPipe, "the writer of the port is gone")
            }
            QueueError::Failed(reason) => io::Error::other(reason.clone()),
        }
    }
}

impl fmt::Display for QueueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            QueueError::Full => f.write_str("the device is not accepting output"),
            QueueError::Closed => f.write_str("the writer of the port is gone"),
            QueueError::Failed(reason) => write!(f, "the writer of the port failed: {reason}"),
        }
    }
}

impl std::error::Error for QueueError {}

/// What the queue knows at any moment.
#[derive(Debug)]
struct State {
    /// The bytes waiting to be written, in the order they were taken.
    chunks: VecDeque<Vec<u8>>,
    /// The bytes waiting, counted.
    queued: usize,
    /// The bytes the worker is writing **right now**.
    inflight: usize,
    /// The most bytes the queue may hold.
    capacity: usize,
    /// The queue is closed: no more bytes are taken.
    closed: bool,
    /// The writer failed, with the reason it gave.
    failed: Option<String>,
}

impl State {
    fn new(capacity: usize) -> State {
        State {
            chunks: VecDeque::new(),
            queued: 0,
            inflight: 0,
            capacity,
            closed: false,
            failed: None,
        }
    }

    /// The bytes the queue is holding — waiting and in flight.
    fn pending(&self) -> usize {
        self.queued + self.inflight
    }
}

/// The state the caller and the worker share.
#[derive(Debug)]
struct Shared {
    state: Mutex<State>,
    /// Signalled when there is work for the worker.
    work: Condvar,
    /// Signalled when there is room again, or when the queue is done.
    space: Condvar,
}

/// The **write queue** — a bounded, cancellable buffer with a worker thread.
///
/// The queue is the port's way of saying "the bytes are mine now": the caller
/// is never held by the device, and the worker is the only thread that waits
/// for one.
pub struct WriteQueue {
    shared: Arc<Shared>,
    /// The worker thread. It is **not** joined on drop: a worker that is
    /// inside a device write is bounded by the device's own write timeout,
    /// and the window must not wait for it.
    worker: Option<JoinHandle<()>>,
}

impl WriteQueue {
    /// **Starts a queue** with a writer of its own thread.
    ///
    /// The capacity is the most bytes the queue may hold; a capacity of zero
    /// is a queue that takes nothing.
    pub fn new<W: Write + Send + 'static>(writer: W, capacity: usize) -> WriteQueue {
        let shared = Arc::new(Shared {
            state: Mutex::new(State::new(capacity)),
            work: Condvar::new(),
            space: Condvar::new(),
        });
        let worker_shared = Arc::clone(&shared);
        let worker = std::thread::Builder::new()
            .name("emuterra-serial-writer".to_string())
            .spawn(move || run(worker_shared, writer))
            .ok();
        if worker.is_none() {
            // A thread that could not be started is a writer that is not
            // there, and the queue says so instead of accepting bytes that
            // nobody will ever write.
            let mut state = lock_ignoring_poison(&shared.state);
            state.failed = Some("the writer's thread could not be started".to_string());
            state.closed = true;
        }
        WriteQueue { shared, worker }
    }

    /// **Hands the bytes over** and answers how many the queue took.
    ///
    /// The queue takes what fits and answers the count: a queue that is full
    /// takes nothing and answers [`QueueError::Full`], so the caller keeps
    /// every byte it offered.
    pub fn enqueue(&self, bytes: &[u8]) -> Result<usize, QueueError> {
        if bytes.is_empty() {
            return Ok(0);
        }
        let mut state = lock_ignoring_poison(&self.shared.state);
        if let Some(reason) = state.failed.clone() {
            return Err(QueueError::Failed(reason));
        }
        if state.closed {
            return Err(QueueError::Closed);
        }
        let room = state.capacity.saturating_sub(state.pending());
        let taken = room.min(bytes.len());
        if taken == 0 {
            return Err(QueueError::Full);
        }
        state.chunks.push_back(bytes[..taken].to_vec());
        state.queued += taken;
        drop(state);
        self.shared.work.notify_one();
        Ok(taken)
    }

    /// The bytes the queue is holding — waiting and in flight.
    pub fn pending(&self) -> usize {
        lock_ignoring_poison(&self.shared.state).pending()
    }

    /// The reason the writer failed, when it did.
    pub fn error(&self) -> Option<String> {
        lock_ignoring_poison(&self.shared.state).failed.clone()
    }

    /// Whether the queue is closed — cancelled, or the writer is gone.
    pub fn is_closed(&self) -> bool {
        lock_ignoring_poison(&self.shared.state).closed
    }

    /// **Waits until the queue is empty**, or the time is up.
    ///
    /// The answer is `Ok(())` when every byte the queue took has been
    /// written, and the reason it could not be when it could not.
    pub fn wait_idle(&self, timeout: Duration) -> Result<(), QueueError> {
        let deadline = Instant::now() + timeout;
        let mut state = lock_ignoring_poison(&self.shared.state);
        loop {
            if state.pending() == 0 {
                return Ok(());
            }
            if let Some(reason) = state.failed.clone() {
                return Err(QueueError::Failed(reason));
            }
            let now = Instant::now();
            if now >= deadline {
                return Err(QueueError::Full);
            }
            let (guard, _) = self
                .shared
                .space
                .wait_timeout(state, deadline - now)
                .expect("the queue's lock");
            state = guard;
        }
    }

    /// **Cancels the queue.**
    ///
    /// No more bytes are taken, the bytes that are waiting are dropped — the
    /// device is gone, and a byte nobody can deliver is not a byte anybody
    /// can be promised — and the worker leaves as soon as the write it is in
    /// returns.
    pub fn close(&self) {
        let mut state = lock_ignoring_poison(&self.shared.state);
        state.closed = true;
        state.chunks.clear();
        state.queued = 0;
        drop(state);
        self.shared.work.notify_all();
        self.shared.space.notify_all();
    }
}

impl fmt::Debug for WriteQueue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WriteQueue")
            .field("pending", &self.pending())
            .field("closed", &self.is_closed())
            .finish()
    }
}

impl Drop for WriteQueue {
    /// **Cancels the queue** when it goes.
    fn drop(&mut self) {
        self.close();
        // The worker is not joined: a worker that is inside a device write is
        // bounded by the device's own write timeout, and the thread that
        // drops the queue must not wait for it.
        self.worker.take();
    }
}

/// The worker's loop: take a chunk, write it, take the next.
fn run<W: Write>(shared: Arc<Shared>, mut writer: W) {
    loop {
        let chunk = {
            let mut state = lock_ignoring_poison(&shared.state);
            loop {
                if state.closed {
                    return;
                }
                if let Some(chunk) = state.chunks.pop_front() {
                    state.queued -= chunk.len();
                    state.inflight += chunk.len();
                    break chunk;
                }
                state = shared
                    .work
                    .wait(state)
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
            }
        };

        let result = writer.write_all(&chunk);

        {
            let mut state = lock_ignoring_poison(&shared.state);
            state.inflight -= chunk.len();
        }
        shared.space.notify_all();

        if let Err(err) = result {
            let mut state = lock_ignoring_poison(&shared.state);
            state.failed = Some(err.to_string());
            state.closed = true;
            state.chunks.clear();
            state.queued = 0;
            drop(state);
            shared.work.notify_all();
            shared.space.notify_all();
            return;
        }
    }
}
