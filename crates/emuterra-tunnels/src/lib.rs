//! `emuterra-tunnels` — the tunnel model, the state machine and, later, the
//! SOCKS5 codec and the pump.
//!
//! ## What "sans-IO" means here, precisely
//!
//! The state machine is fed **events** and the **time** and it answers
//! **actions**. It never opens a socket, never spawns a thread, never sleeps
//! and never reads the clock — the time is an argument, so a test can hand it
//! a fake clock and get the same answer every run.
//!
//! The alternative that was rejected is a tunnel that is a `tokio` task with a
//! `sleep` in it: there, "when do we retry", "may it bind there" and "is the
//! parallel limit full" could only be tested with real timing, and those are
//! exactly the rules a person needs to be sure of.
//!
//! ## What is in this crate today
//!
//! * [`model`] — what a tunnel **is**: [`TunnelKind`] (the three kinds),
//!   [`TunnelId`] and [`TunnelSpec`].
//! * [`state`] — where a tunnel has got to: [`TunnelState`], the
//!   [`TunnelView`] the panel reads, the [`TunnelError`]s, the
//!   [`TunnelSettings`] (the `tunnels.*` keys this crate reads, and
//!   their **first** product readers) and the [`TunnelManager`] — the pure
//!   state machine.
//! * [`retry`] — the **reconnect rule**: how a failure is **classified**
//!   ([`FailureKind`]) and how long the next attempt waits
//!   ([`RetrySchedule`]) — a doubling delay, a jitter whose draw is an
//!   **argument**, and a ceiling applied **after** the jitter.
//! * [`metrics`] — what a tunnel carried: [`TunnelMetrics`] and the
//!   [`TrafficRing`] the panel's sparkline is drawn from.
//! * [`socks`] — the **SOCKS5 codec** (RFC 1928 and RFC 1929): the greeting,
//!   the request and the reply, parsed from bytes and encoded into them. It
//!   is pure like the rest of the crate, and it **never reads past its
//!   input** — the length is checked before the payload is taken.
//! * [`socks_server`] — the **SOCKS5 server** — the `-D` tunnel's half: the
//!   codec driven over a connection, the user name and the password checked
//!   in constant time, a **domain passed on as a name**, and the rule that a
//!   proxy outside the loopback **without a password** is refused outright.
//!   It opens no socket of its own: the listener, the opener and the
//!   credential store are the caller's.
//! * [`pump`] — the **two-way copier** every forward is built on: pure over
//!   the crate's own [`AsyncRead`] / [`AsyncWrite`] traits, a **bounded**
//!   buffer, a half-close that reaches the other side while the other
//!   direction carries on, and an outcome that says **which side** failed.
//! * [`convert`] — the **conversion** from a stored tunnel (the shape of
//!   `tunnels.toml` and of a bookmark's `[[bookmark.tunnels]]`) into the
//!   model, and the **refusals** for a stored tunnel the program cannot run:
//!   an unknown `kind`, a port of zero where a port has to be named, an empty
//!   target — each with the **field** it is about.
//! * [`opener`] — the **door** a forward opens its channels through
//!   ([`ChannelOpener`]): where the channel goes, **who** is asking (the
//!   originator), and the stream the channel is.
//! * [`local`] — the **local forward** (`-L`): the listener, the
//!   `direct-tcpip` channel per accepted connection, the bound on the
//!   connections that are open at once, and the pump between the two
//!   ([`LocalForward::run`]).
//! * [`remote`] — the **remote forward** (`-R`): the server listens, the
//!   channel arrives as `forwarded-tcpip`, and it is carried to the
//!   **configured** local target — never to one the server names
//!   ([`RemoteForward::run`], [`check_remote_bind`]).
//!
//! The rest of the subsystem — the reconnect rule, the runtime and the store
//! — arrives with the tasks that build them, each of them to this crate and
//! not to a front end.
//!
//! ## The four rules this crate already keeps
//!
//! 1. **A tunnel is not a service on the network**: the bind is the loopback
//!    unless the person says otherwise, and saying otherwise needs a
//!    confirmation *and* a warning. The **empty** bind is not the loopback —
//!    it is *unspecified*, and a socket layer reads it as every interface.
//! 2. **The parallel limit is on the tunnels that are up**: a manager that
//!    counted only the running ones would open a second batch while the first
//!    is still binding — and the tunnel that is being started is not counted,
//!    or the limit would refuse the tunnel that is filling its own last place.
//! 3. **A failed tunnel is a failed tunnel, not a stopped one**: the reason is
//!    kept, because a panel that says *failed* without saying why sends the
//!    person to the wrong place. A **refusal** — a bind the person declined,
//!    or a limit that was full — is **not** a failure: it changes nothing and
//!    it closes no session.
//! 4. **A failure is classified**: a **permanent** one is not retried —
//!    retrying a refused password every five minutes locks accounts — and a
//!    **transient** one is retried only when `tunnels.reconnect` is on.
//!
//! ## What is guarded
//!
//! Every transition out of a state is **guarded**: a second `start` of a
//! tunnel that is up is refused, a report of "I am up" for a tunnel that was
//! stopped is refused, and a failure that arrives after a stop is refused —
//! or the session of a tunnel the person shut down on purpose would close
//! itself.

pub mod convert;
pub mod local;
pub mod metrics;
pub mod model;
pub mod opener;
pub mod pump;
pub mod remote;
pub mod retry;
pub mod socks;
pub mod socks_server;
pub mod state;
// The **stall watchdog**: a test run that hangs must say where it waits. It
// is behind the `test-support` feature (and `cfg(test)`), so it is in no
// closure that ships — the crate's own rule is that the model and the state
// machine never spawn a thread, and the watchdog is not either of them.
#[cfg(any(test, feature = "test-support"))]
pub mod stall;

pub use convert::{from_stored, ConvertError, KINDS};
pub use local::{
    BoxFuture, ForwardMetrics, ForwardTarget, Listener, LocalForward, LocalLimits, Timer,
};
pub use metrics::{TrafficRing, TunnelMetrics};
pub use model::{TunnelId, TunnelKind, TunnelSpec};
pub use opener::ChannelOpener;
pub use pump::{pump, AsyncRead, AsyncWrite, ClosedBy, Direction, PumpOutcome, Side, Stream};
pub use remote::{
    check_remote_bind, Inbound, InboundQueue, RemoteBindRefusal, RemoteForward, RemoteForwarder,
    RemoteLimits, RemoteOptions, TargetConnector,
};
pub use retry::{FailureKind, RetrySchedule, JITTER_FRACTION};
pub use socks::{
    encode_auth_status, encode_method_choice, encode_reply, parse_auth, parse_greeting,
    parse_request, unsupported_status, Bound, BoundAddr, Command, Credentials, Greeting, Method,
    Parse, ReplyStatus, SocksError, Target, AUTH_VERSION, SOCKS_VERSION,
};
pub use socks_server::{
    check_proxy_bind, constant_time_eq, reply_for_open_error, ProxyBindRefusal, ProxyError,
    SingleUserVerifier, SleepFn, SocksAuth, SocksLimits, SocksListener, SocksOpener, SocksProxy,
    SocksTimeouts, SocksVerifier, MAX_MESSAGE_BYTES,
};
pub use state::{
    bind_kind, bind_ok, exposure_warning, is_loopback, remote_exposure_warning, BindKind, Exposure,
    TunnelError, TunnelManager, TunnelSettings, TunnelState, TunnelView, LOOPBACK_ADDRESSES,
};
