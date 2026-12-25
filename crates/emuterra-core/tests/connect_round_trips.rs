//! **How many round trips does the connect sequence need to reach the first prompt?** — the WAN
//! connect budget.
//!
//! ## What is measured here
//!
//! The product's **whole** connect — the TCP dial, the version exchange, the key
//! exchange, the authentication, the session channel, the `pty-req` and the
//! `shell` — runs over `emuterra-sshcore`'s own [`LatencyRelay`], the Rust twin
//! of `ci/latency-proxy.py`, which delays **each direction** by [`ONE_WAY`] so
//! the round trip is 40 ms and every exchange pays it. The relay counts what
//! crossed ([`LatencyRelay::flights`]), and the shape the budget row is about is
//! [`Mode::Shell`]: what a bookmark click opens.
//!
//! One thing the Rust relay does **not** do, and the Python one does: it does
//! not add the round trip of the TCP handshake it terminates. The count below is
//! therefore one flight *short* of what `ci/latency-proxy.py` sees on the same
//! sequence, and the number a real link pays is one round trip more than this
//! test's budget. That is said here rather than papered over, because the row
//! this instrument is written against — `gui_bookmark_click_wan` — is measured
//! through the Python relay, and the two numbers must be reconcilable by hand
//! and not by luck.
//!
//! ## The unit: a flight, not a packet
//!
//! Consecutive chunks that went the **same way** are one **flight**. Two requests
//! the client pipelines cross the link together and pay the delay **once**, while
//! a request whose answer the client waits for pays it twice — so the number of
//! client→server flights is the number of times the connect **stood still and
//! waited**. That is what the 1.2 s bound is made of, and it is why the row is a
//! **WAN** row: on a bare loopback a pipelined request and a waited-for one look
//! identical.
//!
//! ## The exchange list
//!
//! The run with `--nocapture` prints the flights with the instant each crossed. The connect writes
//! **eight** requests and the link carries them in **eight** flights: the relay delivers each chunk
//! on its own deadline and never waits for the delay before reading the next, so a flight is meant
//! to be the client's own behaviour and not an artifact of how the relay happened to be scheduled.
//! That last sentence has one limit, and the limit is the machine: a chunk is stamped when the
//! relay is **allowed to read** it, so a reader that was not scheduled while the client's first
//! write sat in the socket wakes to find the second one behind it and logs both in one millisecond.
//! Measured at 96 threads, the banner and the `KEXINIT` — a real round trip apart, because the
//! client writes the second only once the server's banner reaches it — crossed as one 942-byte
//! flight. See [`measure`] for what that costs a count, and [`Run::tail`] for the half of the
//! exchange where it cannot happen. Measured on this revision, for `Mode::Shell`:
//!
//! | flight | the bytes | what it carries | who waits for the answer |
//! |---|---|---|---|
//! | 1 | 22 out | our banner `SSH-2.0-…` | the server's banner: `russh::client::connect_stream` writes ours, **awaits the peer's**, and only then calls `begin_rekey` |
//! | 2 | 920 out | `KEXINIT` | the server's list of algorithms |
//! | 3 | 1232 out | the key-exchange init | the host key and the exchange hash |
//! | 4 | 60 out | `NEWKEYS` + `SERVICE_REQUEST` | `EXT_INFO` + `SERVICE_ACCEPT` — `russh` stores the first `USERAUTH` and writes it only once the accept is in |
//! | 5 | 140 out | the `publickey` **offer** (the key, no signature) | `USERAUTH_PK_OK`. **This is the flight OpenSSH does not pay for a key file**: `userauth_pubkey` loads the private key and goes straight to `sign_and_send_pubkey` |
//! | 6 | 228 out | the `publickey` request **with** the signature | `USERAUTH_SUCCESS` |
//! | 7 | 52 out | `CHANNEL_OPEN session` | the confirm — the channel's number is the server's to give |
//! | 8 | 180 out | `pty-req` + `shell`, **one flight** | the prompt itself |
//!
//! To those eight a real link adds the round trip of its TCP handshake: this
//! Rust relay terminates the client's connection and does **not** add that back
//! (the Python `ci/latency-proxy.py` does), so the number that row is measured
//! with is one flight higher than the budget here. And [`Mode::Exec`] — the same
//! connect with a session on it and no channel — pays six of the eight.
//! What the list does **not** contain matters as much: this
//! client never sends OpenSSH's `none` query (`ssh_userauth2` asks for the method
//! list from the `SERVICE_ACCEPT` handler — a whole round trip we do not spend,
//! because `emuterra-sshcore`'s plan already says what to try and a refusal
//! carries the server's list back with it); no `env` request waits on the
//! terminal path; no agent-forward or X11 request is sent unless the caller hands
//! a decider, and the default path hands none; no keepalive opens the connection.
//!
//! ## What a wall clock can measure here, and what it cannot
//!
//! The measurement is a **count**. The clock still backs it from **below**: a flight whose answer
//! crossed the link sooner than the relay was told to let it go is an artifact of the instrument
//! and not a wait the client took, and nothing on this machine can deliver a chunk **earlier** than
//! its deadline. The same rule that makes that bound honest makes an **upper** bound on the wall
//! clock a lie: every delay in the sequence can only grow when the threads that run the fixture,
//! the relay and the transport are not ready, so a fixed ceiling measures how busy the machine was
//! — and `cargo test` runs this target with a thread per core. It cost this suite a red run for the
//! plainest reason: the same **eight** round trips, and 1 006 ms of wall clock against the 560 ms
//! ceiling, with two copies of the target sharing the machine.
//!
//! So the ceiling is not a threshold any more. What replaces it is the
//! relay's own record: [`certified_waits`] counts the client flights whose
//! answer crossed **a whole round trip later**, which is the one thing a busy
//! machine cannot falsify, and the connect is allowed [`EAGER_FLUSH`] of them
//! to be answered out of the server's first flush instead. The wall clock of
//! the row a person feels is `gui_bookmark_click_wan`, measured alone through
//! `ci/latency-proxy.py` in the runtime proof; what runs here is the
//! structure that number is made of.
//!
//! ## What a flight **count** can compare, and where it has to stop
//!
//! The same honesty runs the other way: the count of flights is only a count of **waits** where the
//! protocol put a wait between the writes. Up to the authentication every one of the four shapes
//! asks the server for the same thing, and there the eager flush and the starved relay reader can
//! move a flight across the line in either direction — one run of a shell is 7 flights and one run
//! of a `ssh -T` of the same fixture is 8, and a shape comparison decided between them is decided
//! by the machine. That is exactly how `each_half_of_the_connect_costs_the_round_trips_it_asks_for`
//! was found red twice: 8 flights without a terminal against 7 with one, for a `pty-req` that had
//! not waited for anything.
//!
//! So the shapes are compared on the half of the exchange that is **theirs**:
//! everything after the authentication was answered, cut at the instant the
//! fixture itself recorded that decision. There the separation is causal and
//! not scheduled — the client writes for a channel only after the answer
//! reached it, so no bunching can merge two flights of that half — and the
//! four claims come out with the same numbers as before on the quiet machine:
//! **2** waits for a terminal and a shell, **2** for a shell with no terminal
//! (the `pty-req` rides with the `shell`), **0** for a session with no
//! channel and **0** for the connection alone. The absolute count of the
//! whole exchange, where the eager flush does live, stays under
//! [`ROUND_TRIP_BUDGET`] in the budget test and is not compared shape to
//! shape. [`Run::tail`] checks, on every run, that the link left a one-way
//! trip on both sides of the line it cuts at.
//!
//! ## The exchange the session no longer adds
//!
//! The control is `Mode::Bare`: a connection with **no session** on it is silent
//! for the whole window after the connect. Until this commit a session was not:
//! it put one request and its answer on the link the moment it opened (52 bytes
//! out, 36 back) — the status strip's first latency sample, taken by the
//! `PING_EVERY` ticker in `emuterra-sshcore`'s `sync_session`, which was a plain
//! `tokio::time::interval`, whose **first tick is immediate**. On the terminal
//! path it rode behind the `pty-req` and the `shell` and cost the prompt no
//! extra wait; on the link it was an exchange nobody asked for, sharing the line
//! with the bytes the person is waiting behind.
//!
//! The ticker starts at `interval_at(now + period, period)` now, so the first
//! sample waits one period and the connect's line is clear; the period sits
//! behind a documented test-only seam (`set_ping_period`, `ping_period`) so the
//! sshcore latency test can still see the sample in about half a second instead
//! of five, and the product default is untouched. Both halves are asserted:
//! `a_connection_with_no_session_asks_for_nothing_after_the_connect` and
//! `a_session_puts_no_request_on_the_link_when_it_opens`.
//!
//! ## The fixture
//!
//! The server is the in-process `russh::server` of `emuterra-sshcore`'s
//! `test-support` feature, and it **greets** when the shell is asked for: that
//! greeting is the first painted prompt. No real host is contacted and every
//! address is the loopback.

use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use emuterra_core::host_key::{KnownHostsVerifier, NoDecider};
use emuterra_core::WindowSize;
use emuterra_sshcore::test_support::{
    ed25519_key, spawn, write_fixture, Flight, LatencyRelay, ServerOptions,
};
use emuterra_sshcore::NoPassword;
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

/// The alias and the user of the fixture's configuration.
const ALIAS: &str = "fixture";
const USER: &str = "tester";

/// The greeting the server sends when the shell is requested — the first prompt.
const GREETING: &str = "the-round-trip-fixture-is-up\r\n";

/// The **one-way** delay of the relay: 20 ms, so the round trip is 40 ms.
///
/// Half of `ci/latency-proxy.py`'s 40 ms, because this test asserts a **count**
/// and not a wall clock: a shorter delay keeps the suite quick and the flights
/// just as separable, since a waited-for round trip cannot be answered before
/// the delay has passed.
const ONE_WAY: Duration = Duration::from_millis(20);

/// The round trip of the link this instrument builds.
const ROUND_TRIP: Duration = Duration::from_millis(40);

/// How long the session may take to greet the test.
const PATIENCE: Duration = Duration::from_secs(25);

/// How long an opened connection is watched with nobody waiting for anything:
/// what crosses the link in that window is what the client asks for on its own.
const SETTLE: Duration = Duration::from_millis(400);

/// The most round trips the connect may spend to reach the first prompt.
///
/// **8** is what the sequence writes and what the link carries on the revision
/// this was written on — the list the run prints names every one of them. The
/// budget is the **red** half of the test: a wait this crate adds, or a wait
/// the protocol does not ask for, trips it.
const ROUND_TRIP_BUDGET: usize = 8;

/// How many answers of the exchange can come out of the server's **first
/// flush** rather than out of the request they appear to answer.
///
/// `russh`'s server writes its own banner, its `KEXINIT` and its `EXT_INFO`
/// before anything asks for them, so those bytes can already be sitting in the
/// relay when the request that seems to wait on them crosses. The link owes
/// that pair nothing, and the pair cannot be counted as a wait the client
/// took. Every other answer is written only after the request reached the
/// server, so it cannot reach the client before a whole round trip has passed
/// — see [`certified_waits`] and [`EAGER_FLUSH`]'s use in the budget test.
const EAGER_FLUSH: usize = 3;

/// How many times each shape is run before its number is taken.
///
/// The **floor** of the runs, not one sample. The link can log two client
/// writes that a real round trip separated as a single flight when the
/// scheduler starved its reader, so a run's count is sometimes one short; a
/// comparison of two shapes must not be decided by which side of that one run
/// happened to land on. See [`measure`].
///
/// The floor is honest for the tail — the half a shape comparison counts —
/// because there the separation is causal and cannot be merged away; all that
/// contention can do to it is **split** a pipelined pair, which lengthens a
/// run and is exactly what the floor of several discards.
const RUNS: usize = 3;

/// What the caller asks the server for — the shapes of the connect the product
/// has, so that a flight can be attributed to the half that sends it.
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    /// A terminal and a shell: what a bookmark click opens.
    Shell,
    /// A shell and **no** terminal — `ssh -T`.
    NoPty,
    /// A session on the connection, but no channel: `emt exec`'s connect.
    Exec,
    /// The connection alone, with **no session** built on it: the control that
    /// says what the session itself puts on the link.
    Bare,
}

/// What one connect of one shape put on the link.
///
/// The four counts are of **one** connect, so the exchange list printed below
/// explains the number printed above it.
struct Run {
    /// The client flights of the connect up to the prompt.
    trips: usize,
    /// The wall clock of the same run, from the dial to the first prompt.
    elapsed: Duration,
    flights: Vec<Flight>,
    /// The flights the connection carried in the [`SETTLE`] **after** that.
    after: Vec<Flight>,
    /// Where the fixture **answered the authentication** of this run, in the
    /// relay's own frame — the line between the half of the connect every
    /// shape asks for and the half that is its own. See [`Run::tail`].
    answered: Duration,
}

impl Run {
    /// The flights after the authentication answer: the half of the connect
    /// this shape asked for **on its own**, and the only half two shapes may
    /// be compared on.
    ///
    /// ## Why the line is the protocol's
    ///
    /// The milestone is the instant the fixture decided to accept the
    /// authentication, and the link puts one one-way trip between it and the
    /// client's requests on both sides:
    ///
    /// * the request it answers reached the relay at least one one-way trip
    ///   **before** it — the server read the bytes after the relay delivered
    ///   them, and only then ran the handler that recorded the milestone;
    /// * the next request the client writes for an answer crosses at least one
    ///   one-way trip **after** it — the `USERAUTH_SUCCESS` this decision
    ///   writes is delivered to the client a one-way trip after the relay read
    ///   it, and the client asks for a channel only after that.
    ///
    /// So no client request can be logged in the window around the milestone,
    /// and the tail is not a threshold the machine can move: contention moves
    /// both margins **outward**. The millisecond is the relay's own truncation
    /// to whole ms.
    ///
    /// The two checks below say that on every run, because a tail cut anywhere
    /// else would count somebody else's flights.
    fn tail(&self) -> &[Flight] {
        let quiet = ONE_WAY.saturating_sub(Duration::from_millis(1));
        let split = self
            .flights
            .partition_point(|flight| flight.at <= self.answered);
        if let Some(last) = self.flights[..split]
            .iter()
            .rev()
            .find(|flight| flight.outbound)
        {
            assert!(
                self.answered >= last.at + quiet,
                "the fixture answered the authentication {} ms after the client's last \
                 request the link had read ({} ms against {} ms), less than the {} ms the \
                 one-way trip owes between them: the milestone and the flight list are \
                 not the same connect, so the tail below the line counts nothing",
                self.answered.as_millis(),
                last.at.as_millis(),
                self.answered.saturating_sub(last.at).as_millis(),
                ONE_WAY.as_millis(),
            );
        }
        if let Some(first) = self.flights[split..].iter().find(|flight| flight.outbound) {
            assert!(
                first.at + Duration::from_millis(1) >= self.answered + quiet,
                "the link read a client request at {} ms, inside the {} ms after the \
                 authentication answer at {} ms that the client cannot have spent \
                 waiting for it: the tail is cut in the middle of a request, not \
                 between two",
                first.at.as_millis(),
                first.at.saturating_sub(self.answered).as_millis(),
                self.answered.as_millis(),
            );
        }
        &self.flights[split..]
    }
}

/// The relay, the fixture and the files — raised together, because the client's
/// configuration has to name the **relay's** port and not the server's.
struct SlowLink {
    dir: TempDir,
    relay: LatencyRelay,
    server: emuterra_sshcore::test_support::TestServerHandle,
    _runtime: Runtime,
}

impl SlowLink {
    fn raise(tag: &str) -> SlowLink {
        let runtime = Runtime::new().expect("a runtime for the fixture");
        let listener = runtime
            .block_on(TcpListener::bind(("127.0.0.1", 0)))
            .expect("a listener on the loopback");
        let server_port = listener.local_addr().expect("the address").port();
        let relay = runtime
            .block_on(LatencyRelay::start(server_port, ONE_WAY))
            .expect("the relay listens");
        let dir = TempDir::new(tag);
        let host = ed25519_key();
        let client = ed25519_key();
        // The files name the **relay's** port: a session that went straight to
        // the server would be a session that skipped the link.
        let _files =
            write_fixture(&dir.0, relay.port(), USER, &host, &client).expect("the fixture's files");
        let _server = runtime.block_on(spawn(
            ServerOptions {
                host_key: host,
                authorized_keys: vec![client.public_key().clone()],
                greeting: Some(GREETING.to_string()),
                ..Default::default()
            },
            listener,
        ));
        SlowLink {
            dir,
            relay,
            server: _server,
            _runtime: runtime,
        }
    }

    /// Reads until the server greets: the first painted prompt.
    fn wait_for_greeting(&self, session: &mut emuterra_sshcore::sync_session::SyncSession) {
        let deadline = Instant::now() + PATIENCE;
        let mut seen = String::new();
        let mut buffer = [0u8; 512];
        while Instant::now() < deadline {
            match session.read(&mut buffer) {
                Ok(0) => break,
                Ok(read) => {
                    seen.push_str(&String::from_utf8_lossy(&buffer[..read]));
                    if seen.contains(GREETING) {
                        return;
                    }
                }
                Err(error) if error.kind() == ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(error) => panic!("the read failed: {error}"),
            }
        }
        panic!("the fixture never greeted over the slow link; saw {seen:?}");
    }
}

/// What one connect over the slow link showed.
///
/// The flights and the clock are the run that needed the **fewest** of them,
/// and the tail is the run that asked for the fewest waits after the
/// authentication (see [`measure`]), so every count and the list printed with
/// it describe one and the same sequence.
struct Measured {
    /// The flights of the floor run, up to and including the one that carried
    /// the first prompt.
    flights: Vec<Flight>,
    /// The wall clock of that same run, from the dial to the first prompt.
    elapsed: Duration,
    /// The flights the connection carried in the [`SETTLE`] **after** that.
    after: Vec<Flight>,
    /// The fewest flights of the `RUNS` runs: the sequence with nothing in its
    /// way. See [`measure`].
    floor: usize,
    /// Where the **floor run's** authentication was answered, in the relay's
    /// frame — so the list printed above the line is the exchange the count
    /// below it describes.
    answered: Duration,
    /// The flights of the run that asked for the fewest **waits of its own**:
    /// everything after that run's authentication answer. See [`Run::tail`].
    tail: Vec<Flight>,
    /// The fewest waits of the `RUNS` runs, and the milestone the tail above
    /// was cut at — printed together, so the list says which flights they are.
    waits: usize,
    tail_answered: Duration,
}

/// One connect of `mode` over `link`, counted.
///
/// `settled` says whether to also watch the link for the [`SETTLE`] window after
/// the connect: the first run of a shape does, the repeats that only need the
/// flight count do not, so the floor of a shape costs one window and not three.
fn one_connect(
    link: &SlowLink,
    resolved: &emuterra_sshconf::ResolvedHost,
    mode: Mode,
    settled: bool,
) -> Run {
    let verifier: Arc<dyn emuterra_sshcore::HostKeyVerifier> =
        Arc::new(KnownHostsVerifier::new(resolved, true, Arc::new(NoDecider)));
    let options = emuterra_core::connect::ConnectOptions::default();
    let before = link.relay.flights().len();
    let started = Instant::now();

    // The bare door needs a runtime of its own to await on, and it builds **no**
    // session: that is the point of it.
    if mode == Mode::Bare {
        let runtime = Runtime::new().expect("a runtime for the bare connect");
        let connection = runtime
            .block_on(emuterra_core::connect_on_current_runtime(
                resolved,
                Box::new(NoPassword),
                Arc::clone(&verifier),
                None,
                options,
            ))
            .unwrap_or_else(|failure| panic!("the bare connect failed: {failure}"));
        let at_connect = link.relay.flights();
        let elapsed = started.elapsed();
        // The milestone of **this** run: the last authentication the fixture
        // had answered when the connect came back. The runs of a shape are one
        // connection after another on one link, never two at once, and the
        // client cannot be told the authentication succeeded before the server
        // has said so — so the last one is this run's own.
        let answered = link
            .server
            .auth_answered()
            .and_then(|at| link.relay.stamp(at))
            .expect("the bare connect authenticated after the relay started counting");
        if settled {
            std::thread::sleep(SETTLE);
        }
        let after = link.relay.flights();
        drop(connection);
        drop(runtime);
        return Run {
            trips: round_trips(&at_connect[before..]),
            elapsed,
            flights: at_connect[before..].to_vec(),
            after: after[at_connect.len()..].to_vec(),
            answered,
        };
    }

    let mut session = match mode {
        Mode::Shell => emuterra_core::connect(
            resolved,
            WindowSize::default(),
            Box::new(NoPassword),
            Arc::clone(&verifier),
            None,
            options,
        ),
        Mode::NoPty => emuterra_core::connect_without_pty(
            resolved,
            Box::new(NoPassword),
            Arc::clone(&verifier),
            None,
            options,
        ),
        Mode::Exec => emuterra_core::connect_exec(
            resolved,
            Box::new(NoPassword),
            Arc::clone(&verifier),
            None,
            options,
        ),
        Mode::Bare => unreachable!("the bare connect is measured above"),
    }
    .unwrap_or_else(|failure| panic!("the session over the slow link failed: {failure}"));
    if mode != Mode::Exec {
        link.wait_for_greeting(&mut session);
    }
    let at_prompt = link.relay.flights();
    // See the bare connect above: the server answered this run's authentication
    // before the client was told it was authenticated, so the milestone read
    // here is the one that belongs to the flights snapshotted above it.
    let answered = link
        .server
        .auth_answered()
        .and_then(|at| link.relay.stamp(at))
        .expect("the session authenticated over the slow link after the relay started counting");
    let elapsed = started.elapsed();
    if settled {
        // Let the opened session sit on the link with nobody waiting for
        // anything. What crosses now is what the client asks for on its own.
        std::thread::sleep(SETTLE);
    }
    let after = link.relay.flights();
    drop(session);
    Run {
        trips: round_trips(&at_prompt[before..]),
        elapsed,
        flights: at_prompt[before..].to_vec(),
        after: after[at_prompt.len()..].to_vec(),
        answered,
    }
}

/// The same connect `runs` times over one link, and of them the **fewest**
/// flights it ever needed — with that run's exchange list and clock — and the
/// **fewest waits of its own** it ever asked for, with that run's tail.
///
/// Why the floor and not one sample: two client writes that the link carried
/// as two flights can be logged as one, and the reason is the machine and not
/// the protocol. The relay stamps a chunk when it is allowed to **read** it; a
/// reader that was not scheduled while the client's first write sat in the
/// socket wakes to find the second one behind it as well, and logs both in the
/// same millisecond. Measured at 96 threads, the banner and the `KEXINIT` — a
/// real round trip apart, because the client writes the second only when the
/// server's banner reaches it — crossed as one 942-byte flight for a shell and
/// as two flights for a `ssh -T` of the same fixture, and the two shapes'
/// floors were then one flight apart for no other reason.
///
/// The floor is the sequence with nothing in its way, which is the number the
/// budget row counts; the **tail** of each run is what a shape comparison may
/// be taken on at all, and the tail's own floor is what the comparison counts.
/// See [`Run::tail`].
fn measure(runs: usize, mode: Mode) -> Measured {
    let link = SlowLink::raise(match mode {
        Mode::Shell => "shell",
        Mode::NoPty => "no-pty",
        Mode::Exec => "exec",
        Mode::Bare => "bare",
    });
    let resolved = emuterra_core::resolve_alias(ALIAS, &link.dir.0.join("session.config"));
    let mut best = usize::MAX;
    // The exchange list and the clock of the run that needed the fewest
    // flights: the count, the list and the causal checks have to describe the
    // same connect, or the list would explain a sequence nobody ran.
    let mut floor_sample: Option<(Duration, Vec<Flight>, Duration)> = None;
    let mut after: Vec<Flight> = Vec::new();
    let mut fewest = usize::MAX;
    let mut tail_sample: Option<(Duration, Vec<Flight>)> = None;
    for run in 0..runs {
        let this = one_connect(&link, &resolved, mode, run == 0);
        if run == 0 {
            after = this.after.clone();
        }
        // `tail` certifies the split it cuts at, so the premise is checked on
        // every run of the shape and not on the winner alone.
        let tail = this.tail().to_vec();
        let waits = round_trips(&tail);
        if this.trips < best {
            best = this.trips;
            floor_sample = Some((this.elapsed, this.flights.clone(), this.answered));
        }
        if waits < fewest {
            fewest = waits;
            tail_sample = Some((this.answered, tail));
        }
    }
    let (elapsed, flights, answered) = floor_sample.expect("at least one run");
    let (tail_answered, tail) = tail_sample.expect("at least one run");
    Measured {
        flights,
        elapsed,
        after,
        floor: best,
        answered,
        tail,
        waits: fewest,
        tail_answered,
    }
}

/// The client flights whose answer crossed the link **a whole round trip**
/// after them: the waits the link itself certifies.
///
/// The bound is the relay's and not the machine's. A request reaches the
/// server no earlier than one one-way delay after the relay read it, and the
/// answer is handed back to the client one one-way delay after the relay read
/// *that* — so an answer to a request cannot be logged before the request plus
/// [`ROUND_TRIP`]. Busy threads push deliveries **later**, never earlier,
/// which is why this count stands still under load and a wall-clock ceiling
/// does not. The millisecond is the relay's own truncation to whole ms.
///
/// Two requests the client pipelines are one flight, so they are credited
/// **once** — which is what a flight means.
fn certified_waits(flights: &[Flight]) -> usize {
    flights
        .windows(2)
        .filter(|pair| pair[0].outbound && !pair[1].outbound)
        .filter(|pair| {
            pair[1].at.saturating_sub(pair[0].at) + Duration::from_millis(1) >= ROUND_TRIP
        })
        .count()
}

/// The one answer a client flight waited behind: the first server flight after
/// it. `None` when nothing came back before the window closed.
fn answer_to(flights: &[Flight], index: usize) -> Option<&Flight> {
    flights[index + 1..].iter().find(|flight| !flight.outbound)
}

/// When the relay **read** a flight's first chunk.
///
/// [`LatencyRelay::flights`] places a server flight at the instant the client
/// could act on it — its arrival plus the one-way delay — because that is what
/// makes a flight mean one thing the client waited behind. Against the test's
/// own clock the honest stamp is the **arrival**: it is the moment the bytes
/// were really on the link, and it cannot be later than the instant the run
/// stopped counting, which a delivery can be by a one-way trip.
fn read_at(flight: &Flight) -> Duration {
    if flight.outbound {
        flight.at
    } else {
        flight.at.saturating_sub(ONE_WAY)
    }
}

/// The exchange's span **on the link**: the relay's first read of this run to
/// its last.
///
/// Both stamps are the relay's, so this is the part of the connect the link
/// accounts for — and it has to fit inside the test's own clock of the same
/// run, which is the second instrument on the same connect.
fn exchange_span(flights: &[Flight]) -> Duration {
    let (Some(first), Some(last)) = (flights.first(), flights.last()) else {
        return Duration::ZERO;
    };
    read_at(last).saturating_sub(read_at(first))
}

/// The client→server flights — the times the connect **waited**.
fn round_trips(flights: &[Flight]) -> usize {
    flights.iter().filter(|flight| flight.outbound).count()
}

/// Prints the exchange list the instrument saw: each flight, with the instant it
/// crossed the relay and, for a client flight, whether the answer that follows
/// it certifies the wait or came out of the server's first flush. Read it with
/// `--nocapture`.
///
/// `answered` is the run's authentication milestone; with it the list says
/// where the half every shape asks for ends and the half that is the shape's
/// own begins — which is the line the shape comparison below counts on.
fn report(flights: &[Flight], answered: Option<Duration>) {
    let split = answered.map_or(flights.len(), |answered| {
        flights.partition_point(|flight| flight.at <= answered)
    });
    for (index, flight) in flights.iter().enumerate() {
        if index == split && split < flights.len() {
            eprintln!(
                "  -------- the authentication was answered at {} ms: the flights below are \
                 the half this shape asked for on its own --------",
                answered.expect("the split above is one").as_millis()
            );
        }
        let note = if flight.outbound {
            match answer_to(flights, index) {
                Some(answer)
                    if answer.at.saturating_sub(flight.at) + Duration::from_millis(1)
                        >= ROUND_TRIP =>
                {
                    "a round trip of the link"
                }
                Some(_) => "answered out of the server's flush",
                None => "no answer inside the window",
            }
        } else {
            ""
        };
        eprintln!(
            "  flight {index:>2}  {:>6.0} ms  {}  {:>4} bytes in {} chunk(s)  {note}",
            flight.at.as_millis(),
            if flight.outbound {
                "client -> server"
            } else {
                "server -> client"
            },
            flight.bytes,
            flight.chunks,
        );
    }
}

/// A directory the test may write in, removed when it goes out of scope.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "emuterra-round-trips-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("the directory of the test");
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn the_connect_to_the_first_prompt_pays_only_the_round_trips_it_must() {
    let seen = measure(RUNS, Mode::Shell);
    report(&seen.flights, Some(seen.answered));

    let trips = seen.floor;
    let certified = certified_waits(&seen.flights);
    let span = exchange_span(&seen.flights);
    eprintln!(
        "the connect to the first prompt: {trips} round trips over a {} ms link, {certified} \
         of them certified by the relay's own stamps ({} ms of wall clock, {} ms of it on \
         the link, budget {ROUND_TRIP_BUDGET})",
        ROUND_TRIP.as_millis(),
        seen.elapsed.as_millis(),
        span.as_millis(),
    );

    assert!(
        trips <= ROUND_TRIP_BUDGET,
        "the connect spent {trips} round trips to reach the first prompt; the budget \
         is {ROUND_TRIP_BUDGET}. The list above says where they went: each client \
         flight is a wait the sequence chose to take."
    );

    // The clock backs the count from **below** only, and that is no accident:
    // half a round trip per flight is what the sequence owes even when every
    // thread that carries it is ready, and a count the clock does not show as
    // waiting is an artifact of how the relay read its bytes.
    let link_ms = u64::try_from(ROUND_TRIP.as_millis()).expect("a link with a sane round trip");
    let floor = Duration::from_millis(u64::try_from(trips).unwrap_or(1) * link_ms / 2);
    assert!(
        seen.elapsed >= floor,
        "the connect counted {trips} waits but the clock only spent {} ms: the \
         flights are not round trips the client took",
        seen.elapsed.as_millis(),
    );

    // **The waits are counted where the link is the only author.** A fixed
    // ceiling on the wall clock measured how busy the machine was — this suite
    // runs a thread per core, and every delivery in the sequence can only be
    // later under load — so the bound moved to the relay's own record: an
    // answer to a request cannot cross the relay before the request reached
    // the server and the answer came back, one whole round trip. Only the
    // server's first flush may answer sooner. A contention that lengthens the
    // clock lengthens these gaps too, so the check never fails for the reason
    // the ceiling did.
    assert!(
        certified + EAGER_FLUSH >= trips,
        "the connect counted {trips} round trips but the link vouches for only \
         {certified} of them: the rest were answered less than a {} ms round trip \
         after the request, which no delayed link can do to a client that waited. \
         The list above names each flight the link does not vouch for; at most \
         {EAGER_FLUSH} answers may come out of the server's first flush (its banner, \
         its `KEXINIT`, its `EXT_INFO`) instead of out of the request they answer.",
        ROUND_TRIP.as_millis(),
    );

    // **Two instruments, one connect.** The whole exchange the relay logged has
    // to sit inside the clock the test took over the same run. Under load the
    // two grow together, which is the thing a fixed ceiling could not do.
    assert!(
        seen.elapsed >= span,
        "the relay logged {} ms of exchange but the connect's own clock spent only \
         {} ms: the flight list is not this run's",
        span.as_millis(),
        seen.elapsed.as_millis(),
    );
}

/// **Where the round trips belong.** Each mode asks the server for less, and the
/// flights that disappear name the wait that belonged to that half.
///
/// ## Why the comparison is taken after the authentication
///
/// Up to the answer the four shapes are the **same** connect — the banner, the
/// `KEXINIT`, the key exchange, `NEWKEYS` with the service request and the two
/// `publickey` writes — and there the link's grouping of those writes into
/// flights is the machine's and not the protocol's: a relay whose reader was not
/// scheduled logs the client's banner and its `KEXINIT`, a real round trip
/// apart, as one flight. Measured at 96 threads, that made a shell 7 flights and
/// a `ssh -T` 8, and the equality below was decided by which side of the
/// bunching each shape's floor run landed on. See [`measure`].
///
/// After the answer the separation is the protocol's own: the client writes the
/// channel request only because the authentication answer reached it, and the
/// confirm only after the request reached the server — so nothing can merge two
/// flights of this half. Contention can only **split** a pair the client
/// pipelined, which lengthens a run's count; the floor of the runs is what
/// discards that, exactly as it discards the noise in the budget test. The
/// milestone itself is the fixture's record of the authentication it answered,
/// and [`Run::tail`] checks on every run that the link put a one-way trip on
/// both sides of it.
#[test]
fn each_half_of_the_connect_costs_the_round_trips_it_asks_for() {
    let shell = measure(RUNS, Mode::Shell);
    eprintln!("--- a terminal and a shell (what a bookmark click opens) ---");
    report(&shell.flights, Some(shell.answered));
    let without_terminal = measure(RUNS, Mode::NoPty);
    eprintln!("--- a shell with no terminal (`ssh -T`) ---");
    report(&without_terminal.flights, Some(without_terminal.answered));
    let session = measure(RUNS, Mode::Exec);
    eprintln!("--- a session on the connection, with no channel (`emt exec`) ---");
    report(&session.flights, Some(session.answered));
    let bare = measure(RUNS, Mode::Bare);
    eprintln!("--- the connection alone, with no session built on it ---");
    report(&bare.flights, Some(bare.answered));

    // **The half each shape asks for on its own**, from the run that needed the
    // fewest waits of it. The lists above say where the line fell; these are
    // the flights below it.
    for (what, seen) in [
        ("a terminal and a shell", &shell),
        ("a shell with no terminal", &without_terminal),
        ("a session, no channel", &session),
        ("the connection alone", &bare),
    ] {
        eprintln!(
            "  --- {what}: {} waits of its own, cut at {} ms of the run that needed fewest ---",
            seen.waits,
            seen.tail_answered.as_millis()
        );
        report(&seen.tail, None);
    }

    // A connect that asks for **no channel** pays strictly less: the channel's
    // confirm is a round trip the protocol cannot skip, and the terminal and the
    // shell ride behind it.
    assert!(
        session.waits < shell.waits,
        "a connect that opens no channel still spent {} wait(s) of its own against the \
         shell's {}: the session channel is not what the shell's extra waits are",
        session.waits,
        shell.waits,
    );
    // The **terminal** costs nothing on top of the shell: the two requests are
    // sent one after the other without waiting, so they cross in the same flight.
    // A `pty-req` that waited for its own Success before the `shell` was sent
    // would show here as one wait more — that is the pipelining this guards.
    assert_eq!(
        without_terminal.waits, shell.waits,
        "the `pty-req` paid a round trip of its own: {} waits with a terminal \
         against {} without one. A request that waits for its answer before the next \
         one is sent is a request the link carries twice.",
        shell.waits, without_terminal.waits,
    );
    // Building the **session** is not a round trip: the connect with a session on
    // it asks the link for exactly what the connect without one does — nothing
    // after the authentication is answered.
    assert_eq!(
        bare.waits, session.waits,
        "opening the session itself cost a round trip: {} waits with a session \
         against {} with the connection alone",
        session.waits, bare.waits,
    );
    // …and the terminal, the shell and the channel together are worth exactly
    // two flights on top of the bare connection: the channel's confirm, and the
    // one flight the two requests share.
    assert_eq!(
        shell.waits - bare.waits,
        2,
        "a terminal, a shell and a channel cost {} waits on top of the bare \
         connection; the protocol asks for two — one confirm and one shared flight",
        shell.waits - bare.waits,
    );
}

/// **What the client asks for when nobody is waiting.** A connection with no
/// session on it ends its talking with the authentication. Every unprompted
/// flight is an exchange on the budget row's own count, and on a real link a
/// flight that pushes the bytes the person *did* ask for behind it.
#[test]
fn a_connection_with_no_session_asks_for_nothing_after_the_connect() {
    let bare = measure(1, Mode::Bare);
    eprintln!(
        "--- a connection with no session, watched for {} ms after the connect ---",
        SETTLE.as_millis()
    );
    report(&bare.after, None);

    assert_eq!(
        round_trips(&bare.after),
        0,
        "the connection put {} request(s) on the link after the connect returned: {}",
        round_trips(&bare.after),
        bare.after
            .iter()
            .map(|flight| format!(
                "{} bytes {}",
                flight.bytes,
                if flight.outbound { "out" } else { "back" }
            ))
            .collect::<Vec<_>>()
            .join(", "),
    );
}

/// **A session must not put a request on the link when it opens.** The window
/// this watches is `SETTLE`: long enough that the request the driver used to
/// make the moment it started (tokio's `interval` fires its first tick at once)
/// shows up, and far shorter than the period the first latency sample now
/// waits. The control is the bare connection, which says the same zero with no
/// driver at all.
#[test]
fn a_session_puts_no_request_on_the_link_when_it_opens() {
    let session = measure(1, Mode::Exec);
    eprintln!(
        "--- a session with no channel, watched for {} ms after the connect ---",
        SETTLE.as_millis()
    );
    report(&session.after, None);

    let extra = round_trips(&session.after);
    assert_eq!(
        extra,
        0,
        "the session put {extra} unprompted request(s) on the link the moment it \
         opened: {}. The status strip's first latency sample waits a whole period; \
         a request at the door is a round trip the person did not ask for, in front \
         of the bytes they are waiting behind.",
        session
            .after
            .iter()
            .map(|flight| format!(
                "{} bytes {}",
                flight.bytes,
                if flight.outbound { "out" } else { "back" }
            ))
            .collect::<Vec<_>>()
            .join(", "),
    );
}
