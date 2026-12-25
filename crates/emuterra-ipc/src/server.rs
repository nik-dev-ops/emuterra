//! The server: the accept loop, the peer check and the dedup table.
//!
//! # What the server does with one connection
//!
//! 1. **The peer's identity is read and compared.** A peer that is not this
//!    user is **not answered** — the connection is closed without a word,
//!    because an answer would tell that peer that something is listening.
//! 2. **The request is read with the bound in force.** The frame's own length
//!    check is the protocol's; the bound here is the server's, and it is the
//!    same number the client was told.
//! 3. **A request of another protocol version is answered**, not dropped: the
//!    answer names the versions this build speaks.
//! 4. **A request whose id has been answered before is answered from the dedup
//!    table**, so a retry does not act twice.
//! 5. **Everything else goes to the handler**, and the handler's answer is
//!    remembered before it is written.
//!
//! # One request per connection
//!
//! The protocol carries one request at a time on a connection, and that is
//! what makes the peer check cheap and the retry safe: a connection's peer is
//! checked **once**, and the id that travels with the request is what makes a
//! second connection with the same id a replay rather than a second act.
//!
//! # Each connection is answered on its own thread
//!
//! The accept loop **accepts and hands the connection to a worker**. It does
//! **not** run the handler itself: the window's handler is the one that waits
//! (for the window, for a person, for a masked panel), and a handler that runs
//! on the accept thread holds **every other client** for as long as the person
//! takes to type. A client that connects and says nothing at all held the
//! loop for the whole `idle_timeout`.
//!
//! So a slow or silent client costs **its own connection** and nothing else.
//! The workers are **bounded by a small pool** ([`DEFAULT_WORKERS`]), the
//! connection's own read and write deadlines stay in force, and a handler that
//! panics is caught **on the worker's thread** and answered as an internal
//! fault — the accept loop is the window's only way of hearing anybody.
//!
//! # The dedup table is in-flight aware
//!
//! With connections served in parallel, "look up, act, remember" would not be
//! atomic: two connections with the same id would both act, and the client's
//! retry reuses the id (`call_with_id`), so a retry would open two tabs.
//!
//! So the id is **claimed before the handler runs**. A second connection with
//! the same id **waits for the first's answer** instead of acting again, and
//! the answer it gets is the same one.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::audit;
use crate::endpoint::Endpoint;
use crate::error::IpcError;
use crate::platform;
use crate::protocol::{read_frame, write_frame, Answer, ErrorCode, Request};

/// How many connections the server serves **at the same time**, unless the
/// caller says otherwise.
///
/// No settings key holds this number. The number is exported so that a
/// caller that has a reason to want another one
/// ([`Server::bind_with_workers`]) has a name to start from.
pub const DEFAULT_WORKERS: usize = 8;

/// The rule that decides whether a peer may talk to this window.
///
/// **The ids are strings and not numbers**, because the two platforms answer
/// with different things: a numeric uid on Unix, a SID on Windows. The rule
/// itself is the same — *the peer must be this user* — and one function
/// answers it, so the two platforms cannot drift apart.
///
/// The function is **pure and takes the ids as arguments**, which is what
/// makes it testable: the test injects a uid that is not ours and asks the
/// question, and the answer is the same on a machine with one user and on a
/// machine with two.
pub fn peer_allowed(peer_id: &str, own_id: &str) -> bool {
    peer_id == own_id
}

/// The table of the answers already given, by the id of the request that
/// asked for them, **and the ids that are in flight**.
///
/// The capacity is `cli.ipc_dedup_entries` — and **zero is a value**: a table
/// of no entries remembers nothing, so every request acts. That is the right
/// behaviour for a person who does not want a retry to be answered twice,
/// and it is why the capacity is a number and not a flag.
///
/// The table is **safe to share between threads**: every method takes `&self`
/// and the state behind it is behind a mutex, because the accept loop hands
/// the table to every worker.
#[derive(Debug, Default)]
pub struct Dedup {
    state: Arc<Mutex<DedupState>>,
}

#[derive(Debug, Default)]
struct DedupState {
    /// How many answers are remembered at most.
    capacity: usize,
    /// The answers already given, oldest first.
    entries: VecDeque<(u64, Answer)>,
    /// The ids that are **running**: the claim is made before the handler
    /// runs, so a second connection with the same id waits instead of acting
    /// again.
    in_flight: HashMap<u64, Arc<Flight>>,
}

/// One running request, and the answer it will give.
#[derive(Debug, Default)]
pub struct Flight {
    /// The answer, once there is one.
    answer: Mutex<Option<Answer>>,
    /// Woken when the answer is there.
    ready: Condvar,
}

impl Flight {
    /// Waits for the answer, for at most `timeout`.
    ///
    /// The wait is **bounded**: a waiting connection that is answered with
    /// "the other one is still running" is a fact the client can act on, and a
    /// thread that waits for ever is a thread the window never gets back.
    pub fn wait(&self, timeout: Duration) -> Option<Answer> {
        let mut slot = lock(&self.answer);
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(answer) = slot.as_ref() {
                return Some(answer.clone());
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return None;
            }
            let (guard, outcome) = self
                .ready
                .wait_timeout(slot, remaining)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            slot = guard;
            if outcome.timed_out() && slot.is_none() {
                return None;
            }
        }
    }
}

/// What the server has to do with a request whose id it has just seen.
#[derive(Debug)]
pub enum Claim {
    /// The id is **ours**: the handler runs and the claim is finished with
    /// its answer.
    Owned(ClaimGuard),
    /// Another connection is running this id: **wait for its answer**.
    InFlight(Arc<Flight>),
    /// The answer was given before: replay it.
    Answered(Answer),
    /// The table remembers nothing (its capacity is zero): the handler runs
    /// and nothing is remembered.
    Unclaimed,
}

/// The right to run the handler for an id — and the duty to finish the claim.
///
/// The guard finishes the claim **whether the handler answered or not**: a
/// claim that is dropped without an answer releases the id and lets the
/// waiting connections go with a fault, so a second connection with the same
/// id never waits for ever.
#[derive(Debug)]
pub struct ClaimGuard {
    state: Arc<Mutex<DedupState>>,
    flight: Arc<Flight>,
    id: u64,
    answered: bool,
}

impl ClaimGuard {
    /// The answer is given: the id is released, the answer is remembered and
    /// the connections that are waiting for it are woken.
    pub fn finish(mut self, answer: Answer) {
        self.answered = true;
        {
            let mut slot = lock(&self.flight.answer);
            *slot = Some(answer.clone());
        }
        self.flight.ready.notify_all();
        {
            let mut state = lock(&self.state);
            state.in_flight.remove(&self.id);
            state.remember(self.id, answer);
        }
    }
}

impl Drop for ClaimGuard {
    fn drop(&mut self) {
        if self.answered {
            return;
        }
        // The claim was never finished — the handler was cancelled, or the
        // thread that held it died. The id is released and the waiters are
        // given a fault, because a waiter that waits for ever is worse than a
        // waiter that is told the truth.
        {
            let mut state = lock(&self.state);
            state.in_flight.remove(&self.id);
        }
        {
            let mut slot = lock(&self.flight.answer);
            if slot.is_none() {
                *slot = Some(Answer::err(
                    self.id,
                    ErrorCode::Internal,
                    "the request was not carried out, and the window will not act on it again",
                ));
            }
        }
        self.flight.ready.notify_all();
    }
}

impl Dedup {
    /// A table that remembers the last `capacity` answers.
    pub fn new(capacity: usize) -> Self {
        Dedup {
            state: Arc::new(Mutex::new(DedupState {
                capacity,
                ..DedupState::default()
            })),
        }
    }

    /// The answer this id was given before, if there is one.
    pub fn lookup(&self, id: u64) -> Option<Answer> {
        let state = lock(&self.state);
        state
            .entries
            .iter()
            .find(|(seen, _)| *seen == id)
            .map(|(_, answer)| answer.clone())
    }

    /// Remembers an answer, and forgets the oldest one when the table is
    /// full.
    ///
    /// A capacity of **zero** remembers nothing: the answer is not stored, and
    /// the table stays empty.
    pub fn remember(&self, id: u64, answer: Answer) {
        let mut state = lock(&self.state);
        state.remember(id, answer);
    }

    /// How many answers are remembered.
    pub fn len(&self) -> usize {
        lock(&self.state).entries.len()
    }

    /// Whether the table is empty.
    pub fn is_empty(&self) -> bool {
        lock(&self.state).entries.is_empty()
    }

    /// How many answers the table holds at most.
    pub fn capacity(&self) -> usize {
        lock(&self.state).capacity
    }

    /// **Claims** an id: the caller may run the handler for it.
    ///
    /// The claim is made **before** the handler runs, so two connections
    /// with the same id can never both act — the second one **waits for the
    /// first's answer**.
    pub fn claim(&self, id: u64) -> Claim {
        let mut state = lock(&self.state);
        if state.capacity == 0 {
            // A table that remembers nothing protects nothing: every request
            // acts, which is what a person who set the capacity to zero asked
            // for.
            return Claim::Unclaimed;
        }
        if let Some((_, answer)) = state.entries.iter().find(|(seen, _)| *seen == id) {
            return Claim::Answered(answer.clone());
        }
        if let Some(flight) = state.in_flight.get(&id) {
            return Claim::InFlight(Arc::clone(flight));
        }
        let flight = Arc::new(Flight::default());
        state.in_flight.insert(id, Arc::clone(&flight));
        Claim::Owned(ClaimGuard {
            state: Arc::clone(&self.state),
            flight,
            id,
            answered: false,
        })
    }
}

impl DedupState {
    /// Remembers an answer and forgets the oldest one when the table is full.
    fn remember(&mut self, id: u64, answer: Answer) {
        if self.capacity == 0 {
            return;
        }
        self.entries.push_back((id, answer));
        while self.entries.len() > self.capacity {
            self.entries.pop_front();
        }
    }
}

/// The lock of a mutex, taking a poisoned mutex's contents with it.
///
/// A poisoned mutex means a thread **panicked while holding it**, and the
/// state behind it is the state the program had — the answer is to carry on
/// with it, not to refuse every request from then on.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The pool of the workers: how many connections are served at the same time.
#[derive(Debug, Clone)]
struct Pool {
    inner: Arc<PoolInner>,
}

#[derive(Debug)]
struct PoolInner {
    limit: usize,
    live: Mutex<usize>,
    free: Condvar,
}

impl Pool {
    /// A pool of at least one worker.
    fn new(limit: usize) -> Self {
        Pool {
            inner: Arc::new(PoolInner {
                limit: limit.max(1),
                live: Mutex::new(0),
                free: Condvar::new(),
            }),
        }
    }

    /// Waits for a free slot.
    fn acquire(&self) {
        let mut live = lock(&self.inner.live);
        while *live >= self.inner.limit {
            live = self
                .inner
                .free
                .wait(live)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
        *live += 1;
    }

    /// Gives the slot back.
    fn release(&self) {
        let mut live = lock(&self.inner.live);
        *live = live.saturating_sub(1);
        self.inner.free.notify_one();
    }
}

/// A listening IPC server.
#[derive(Debug)]
pub struct Server {
    listener: platform::Listener,
    endpoint: Endpoint,
    max_message: u64,
    dedup: Arc<Dedup>,
    idle_timeout: Duration,
    workers: usize,
}

impl Server {
    /// Binds the endpoint and is ready to accept.
    ///
    /// `max_message` is the bound on one frame (`cli.ipc_max_message_bytes`),
    /// `dedup_entries` is the size of the dedup table
    /// (`cli.ipc_dedup_entries`), and `idle_timeout` is how long a connection
    /// may say nothing before it is dropped — a client that connects and
    /// sends nothing must not hold the server for ever.
    ///
    /// The number of workers is [`DEFAULT_WORKERS`]; a caller that wants
    /// another number uses [`Server::bind_with_workers`].
    pub fn bind(
        endpoint: &Endpoint,
        max_message: u64,
        dedup_entries: usize,
        idle_timeout: Duration,
    ) -> Result<Self, IpcError> {
        Self::bind_with_workers(
            endpoint,
            max_message,
            dedup_entries,
            idle_timeout,
            DEFAULT_WORKERS,
        )
    }

    /// Binds the endpoint with a number of workers of the caller's choosing.
    pub fn bind_with_workers(
        endpoint: &Endpoint,
        max_message: u64,
        dedup_entries: usize,
        idle_timeout: Duration,
        workers: usize,
    ) -> Result<Self, IpcError> {
        let listener = platform::Listener::bind(endpoint)?;
        Ok(Server {
            listener,
            endpoint: endpoint.clone(),
            max_message,
            dedup: Arc::new(Dedup::new(dedup_entries)),
            idle_timeout,
            workers: workers.max(1),
        })
    }

    /// The endpoint the server listens on.
    pub fn endpoint(&self) -> &Endpoint {
        &self.endpoint
    }

    /// The dedup table, for a caller that wants to look at it.
    pub fn dedup(&self) -> &Dedup {
        &self.dedup
    }

    /// Accepts connections for ever, answering each with the handler.
    ///
    /// The accept loop **does not run the handler**: it accepts, checks the
    /// peer and hands the connection to a worker. A handler that waits —
    /// for the window, for a person, for a masked panel — therefore costs
    /// **its own connection** and nothing else, and a client that connects
    /// and says nothing holds **its own** worker for the whole
    /// `idle_timeout` and nobody else's.
    ///
    /// The handler is called on **a worker's thread**, so it may be shared
    /// between them; it is caught there too, so a handler that panics is
    /// answered as an internal fault and the server carries on.
    pub fn accept_loop<F>(self, handler: F) -> !
    where
        F: Fn(Request) -> Answer + Send + Sync + 'static,
    {
        let Server {
            mut listener,
            endpoint: _,
            max_message,
            dedup,
            idle_timeout,
            workers,
        } = self;
        let handler = Arc::new(handler);
        let pool = Pool::new(workers);
        let own_id = platform::own_id();
        loop {
            let mut stream = match listener.accept() {
                Ok(stream) => stream,
                // An accept that fails is not the end of the server: the
                // connection that failed is gone, and the next one may work.
                Err(_) => continue,
            };
            // The peer check comes **first**: a connection from another user
            // is closed before a single byte is read.
            match stream.peer_id() {
                Ok(peer) if peer_allowed(&peer, &own_id) => {}
                // Not answered: closing says nothing that an answer would
                // not say better to a peer that has no business here.
                Ok(_) => continue,
                Err(_) => continue,
            }
            // The connection's own deadlines stay in force: a client that
            // stops talking is dropped by the worker that owns it, and by
            // nobody else.
            //
            // The borrow is written out because the two platforms' setters
            // differ — the Unix one asks the kernel, the Windows one writes a
            // deadline into the stream — and a mutable borrow is what makes
            // the binding mutable on both.
            let stream_ref: &mut platform::Stream = &mut stream;
            if stream_ref.set_timeouts(idle_timeout).is_err() {
                continue;
            }
            // The connection is handed to a worker. The pool is bounded, so a
            // burst of connections waits in the kernel's backlog rather than
            // in a thread the window cannot afford.
            pool.acquire();
            let handler = Arc::clone(&handler);
            let dedup = Arc::clone(&dedup);
            let worker_pool = pool.clone();
            std::thread::spawn(move || {
                serve_connection(
                    stream,
                    handler.as_ref(),
                    dedup.as_ref(),
                    max_message,
                    idle_timeout,
                );
                worker_pool.release();
            });
        }
    }
}

/// Answers one connection: read the request, ask the table, run the handler,
/// write the answer.
fn serve_connection<F>(
    mut stream: platform::Stream,
    handler: &F,
    dedup: &Dedup,
    max_message: u64,
    idle_timeout: Duration,
) where
    F: Fn(Request) -> Answer + Send + Sync + 'static,
{
    let request: Request = match read_frame(&mut stream, max_message) {
        Ok(request) => request,
        Err(_) => return,
    };
    // The **audit of the channel**: the frame that arrived, in the
    // wire's own JSON. It is recorded only when a proof names the file (see
    // [`crate::audit`]), and it is what the proof searches for a secret in.
    if let Ok(body) = serde_json::to_vec(&request) {
        audit::record("in", &body);
    }
    // A **long** command (`Exec`) is answered in longer than a tick, so the
    // connection's deadlines are stretched to the bound that command has.
    // The deadline is set **after** the request was read, so the ordinary
    // bound still governs a client that says nothing.
    if request.cmd.is_long() {
        let bound = request.cmd.timeout_bound();
        let stream_ref = &mut stream;
        let _ = stream_ref.set_timeouts(bound);
    }
    let id = request.id;
    let answer = if !request.version_is_supported() {
        request.version_refusal()
    } else {
        match dedup.claim(id) {
            // A retry: the answer is the one that was given then, and the
            // handler is **not** called again.
            Claim::Answered(answer) => answer,
            // The table remembers nothing: the handler runs and nothing is
            // remembered.
            Claim::Unclaimed => run_handler(handler, request),
            // Our claim: the handler runs and the answer is remembered before
            // it is written, so a retry that comes while it runs waits.
            Claim::Owned(guard) => {
                let answer = run_handler(handler, request);
                guard.finish(answer.clone());
                answer
            }
            // Another connection is running this id: **wait for its answer**
            // instead of acting again.
            Claim::InFlight(flight) => match flight.wait(idle_timeout) {
                Some(answer) => answer,
                None => Answer::err(
                    id,
                    ErrorCode::Internal,
                    "another request with this id is still running, and it did not answer in time",
                ),
            },
        }
    };
    // The answer, in the wire's own JSON: a `SecretPrompt`'s answer carries
    // the secret, and the audit has to see it to be worth anything.
    if let Ok(body) = serde_json::to_vec(&answer) {
        audit::record("out", &body);
    }
    let _ = write_frame(&mut stream, &answer, max_message);
}

/// Runs the handler, and catches a panic that would otherwise take the
/// worker with it.
///
/// The accept loop is the window's only way of hearing anybody, and a dead
/// loop is a window that cannot be driven at all — so the panic is caught
/// here, on the **worker's** thread, and answered as an internal fault.
fn run_handler<F>(handler: &F, request: Request) -> Answer
where
    F: Fn(Request) -> Answer + Send + Sync + 'static,
{
    let id = request.id;
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| handler(request))) {
        Ok(answer) => answer,
        Err(_) => Answer::err(
            id,
            ErrorCode::Internal,
            "the window's own handler failed, and the request was not carried out",
        ),
    }
}
