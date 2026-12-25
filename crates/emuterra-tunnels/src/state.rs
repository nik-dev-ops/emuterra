//! The tunnel **state machine** and the three settings it reads.
//!
//! ## The rule this module exists for
//!
//! A tunnel's decisions — *may it bind there*, *is another one already
//! running*, *what does the panel say now* — are decisions, and a decision
//! that lives inside a `tokio` task can only be tested with real timing. So
//! the state machine is **pure**: it is fed an event and the **time** and it
//! changes a state. The time is an **argument** (`std::time::Instant`), never
//! a clock the module reads, and the module opens no socket and spawns no
//! thread.
//!
//! ## The states
//!
//! ```text
//! Pending ──start──▶ Starting ──on_connected──▶ Running
//!    │                    │                        │
//!    │                    └──on_failure──▶ Failed ◀──┘
//!    └──start (refused)──▶ Failed
//!
//! Starting/Running ──on_failure(transient, reconnect on)──▶ Backoff
//! Backoff ──retry──▶ Starting
//! ```
//!
//! **Every transition is guarded.** An event that cannot happen in the
//! tunnel's current state is **refused** with a sentence that says which
//! state the tunnel is in — a `Stopped` tunnel must not come back to life
//! because a worker reported "I am up" after the person pressed stop, and a
//! second `start` must not silently reset a tunnel that is carrying traffic.
//!
//! `Backoff` is the state the reconnect rule uses. It is declared here, in
//! the same enum, so that the panel and the manager cannot disagree about
//! which states exist.

use std::collections::BTreeSet;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use emuterra_session::Settings;

use crate::model::{TunnelId, TunnelKind, TunnelSpec};
use crate::retry::{FailureKind, RetrySchedule, JITTER_FRACTION};

/// The canonical names of the loopback.
///
/// They are a **fact of the network** and not a setting: a tunnel that binds
/// one of them is reachable from this machine only, which is what makes it a
/// tunnel and not a service on the network.
///
/// The list is the **canonical spellings** and not the whole rule —
/// [`is_loopback`] also knows the whole of `127.0.0.0/8`, the IPv4-mapped
/// form and the shorthand, because a rule that refuses `127.0.0.2` with a
/// sentence about *a service on the network* is wrong about it.
pub const LOOPBACK_ADDRESSES: [&str; 3] = ["127.0.0.1", "::1", "localhost"];

/// What a bind address **is**.
///
/// The three answers are three different facts, and the empty one is the
/// dangerous one: an empty bind names **no address at all**, and every socket
/// layer reads it as *every interface*. It is therefore **not** the loopback,
/// and it is not silently the loopback either.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BindKind {
    /// The loopback — reachable from this machine only.
    Loopback,
    /// **Nothing at all**: the empty address, which a socket layer reads as
    /// *every interface*.
    Unspecified,
    /// Some other address — a service on the network.
    Other,
}

/// What a bind address is.
///
/// The empty bind is **unspecified** and not the loopback: the model's own
/// rule is "the bind is the loopback unless the person says otherwise", and
/// `""` says nothing — it is what a socket layer reads as *every interface*.
///
/// The loopback is recognised by its **shape** and not by an exact string:
/// the whole of `127.0.0.0/8` (so `127.0.0.2` and the shorthand `127.1` are
/// loopbacks), `::1`, the IPv4-mapped `::ffff:127.0.0.1` and the name
/// `localhost`. A rule that refuses a legitimate loopback with a sentence
/// about *a service on the network* is wrong about it.
pub fn bind_kind(bind: &str) -> BindKind {
    let bind = bind.trim();
    if bind.is_empty() {
        return BindKind::Unspecified;
    }
    if bind.eq_ignore_ascii_case("localhost") {
        return BindKind::Loopback;
    }
    if let Some(octets) = ipv4_octets(bind) {
        return if octets[0] == 127 {
            BindKind::Loopback
        } else {
            BindKind::Other
        };
    }
    if is_ipv6_loopback(bind) {
        return BindKind::Loopback;
    }
    BindKind::Other
}

/// Whether `bind` is the loopback.
///
/// The **empty** bind is **not** the loopback: it is unspecified, and a
/// socket layer reads it as *every interface*. Use [`bind_kind`] when the
/// difference matters.
pub fn is_loopback(bind: &str) -> bool {
    bind_kind(bind) == BindKind::Loopback
}

/// The octets of an IPv4 address, in the shorthand the platform accepts.
///
/// `127.0.0.1`, `127.1` and `127` are all addresses, and the first octet is
/// what decides whether they are loopbacks. A name with more than four parts
/// is not an address at all.
fn ipv4_octets(bind: &str) -> Option<Vec<u8>> {
    let parts: Vec<&str> = bind.split('.').collect();
    if parts.is_empty() || parts.len() > 4 {
        return None;
    }
    let mut octets = Vec::with_capacity(parts.len());
    for part in parts {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let value: u32 = part.parse().ok()?;
        if value > 255 {
            return None;
        }
        octets.push(value as u8);
    }
    Some(octets)
}

/// Whether an IPv6 address is the loopback.
///
/// `::1` and the IPv4-mapped form (`::ffff:127.0.0.1`) are loopbacks; the
/// unspecified `::` is **not**, and neither is anything else.
fn is_ipv6_loopback(bind: &str) -> bool {
    if bind.eq_ignore_ascii_case("::1") {
        return true;
    }
    let Some(mapped) = bind.strip_prefix("::ffff:") else {
        return false;
    };
    // The mapped address may itself be written in the hexadecimal form.
    if let Some(octets) = ipv4_octets(mapped) {
        return octets[0] == 127;
    }
    mapped.eq_ignore_ascii_case("7f00:1")
}

/// Whether a tunnel may bind `bind`.
///
/// **The rule:** the bind is the loopback unless the person says otherwise, and
/// saying otherwise is **warned about** — so a bind outside the loopback is
/// refused unless it is **confirmed**.
///
/// The confirmation is **not** a setting and it is **not** the warning: the
/// warning (`tunnels.expose_bind_warning`) is a sentence the program shows,
/// and the confirmation is the person's answer to a question the program asked.
/// Turning the warning off is not an answer to that question — otherwise a
/// setting nobody meant to touch would silently expose a tunnel to the
/// network.
///
/// An **unspecified** bind (the empty one) is refused the same way, with its
/// own sentence: it is not the loopback and it names every interface.
///
/// The reason is returned as a **sentence**, because the panel and the CLI
/// both show it and a refusal without a reason is a refusal a person cannot
/// act on.
pub fn bind_ok(bind: &str, confirmed: bool) -> Result<(), String> {
    match bind_kind(bind) {
        BindKind::Loopback => Ok(()),
        BindKind::Unspecified => {
            if confirmed {
                Ok(())
            } else {
                Err(
                    "the bind is unspecified: an empty bind is every interface — name an \
                     address, or confirm it to go on"
                        .to_string(),
                )
            }
        }
        BindKind::Other => {
            if confirmed {
                Ok(())
            } else {
                Err(format!(
                    "the bind `{bind}` is outside the loopback: a tunnel there is a service on \
                     the network — confirm it to go on"
                ))
            }
        }
    }
}

/// The warning a bind outside the loopback gets.
///
/// It is a **separate** sentence from the refusal, because the two answer two
/// questions: the refusal says *may this start*, and the warning says *what
/// does this expose*. `tunnels.expose_bind_warning` decides whether the
/// second one is shown at all.
pub fn exposure_warning(bind: &str) -> String {
    match bind_kind(bind) {
        BindKind::Unspecified => "the bind is unspecified: the tunnel is reachable from every \
             interface"
            .to_string(),
        BindKind::Loopback => format!("the bind `{bind}` is the loopback: nothing is exposed"),
        BindKind::Other => {
            format!("the bind `{bind}` is outside the loopback: the tunnel is reachable from the network")
        }
    }
}

/// The warning a **`-R`** tunnel gets.
///
/// The exposure of a remote forward is decided on the **server**, and the
/// server's `GatewayPorts` is a setting the program **cannot see** — so the
/// warning is ours and it says what we asked for and what we cannot know.
pub fn remote_exposure_warning(gateway_ports: bool) -> String {
    if gateway_ports {
        "the server was asked to listen outside the loopback: `GatewayPorts` is the server's \
         setting and the program cannot see whether it was allowed"
            .to_string()
    } else {
        "the tunnel listens on the server: `GatewayPorts` is the server's setting, so the \
         program cannot see whether it listens outside the loopback"
            .to_string()
    }
}

/// Where a tunnel has got to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TunnelState {
    /// Added, not started.
    Pending,
    /// Started; the listener or the channel is being opened.
    Starting,
    /// Open and carrying traffic.
    Running,
    /// Failed and waiting for the reconnect rule.
    ///
    /// A **transient** failure of a tunnel whose reconnect is on goes here,
    /// and the rule that owns the state is the **reconnect rule**: the tunnel
    /// is tried again after a delay that doubles and is capped.
    ///
    /// It holds **no slot** of the parallel limit — a tunnel that is waiting
    /// is not one that is up.
    Backoff,
    /// Stopped on purpose.
    Stopped,
    /// Failed, with the reason.
    Failed,
}

impl TunnelState {
    /// The state's own name, for a sentence.
    pub fn as_str(self) -> &'static str {
        match self {
            TunnelState::Pending => "pending",
            TunnelState::Starting => "starting",
            TunnelState::Running => "running",
            TunnelState::Backoff => "backoff",
            TunnelState::Stopped => "stopped",
            TunnelState::Failed => "failed",
        }
    }

    /// Whether the tunnel is **using** a slot of the parallel limit.
    ///
    /// A tunnel that is starting holds its slot: the limit is on the tunnels
    /// that are **on their way up** as well as on the ones that are up, or a
    /// manager that counted only the running ones would open a second batch
    /// while the first one is still binding.
    pub fn occupies_a_slot(self) -> bool {
        matches!(self, TunnelState::Starting | TunnelState::Running)
    }

    /// Whether the tunnel may be **started**.
    ///
    /// A tunnel that is **up** (`Starting`, `Running`) may not: a second
    /// `start` of a tunnel that is carrying traffic would open a **second**
    /// listener on the same port, that listener would fail, and the tunnel
    /// would be marked *failed* while the first one is still running.
    ///
    /// A tunnel that was **stopped on purpose** or that **failed** may be
    /// started again — that is the restart, and it is two calls (`stop`, then
    /// `start`) so that the caller closes the old listener in between.
    ///
    /// A tunnel in **`Backoff`** is **not** in this list: the reconnect rule
    /// owns that state and its own door is [`TunnelManager::retry`], so that
    /// the person and the rule cannot start the same tunnel twice.
    pub fn may_be_started(self) -> bool {
        matches!(
            self,
            TunnelState::Pending | TunnelState::Stopped | TunnelState::Failed
        )
    }

    /// Whether the tunnel may **fail** right now.
    ///
    /// A tunnel that was stopped on purpose does not fail afterwards: the
    /// failure that arrives after the stop is the old listener dying, and
    /// with `exit_on_failure` it would close the session of a tunnel the
    /// person shut down on purpose.
    ///
    /// A tunnel in **`Backoff`** may fail: that is the retry attempt failing,
    /// and the next delay is the next one of the doubling series.
    pub fn may_fail(self) -> bool {
        matches!(
            self,
            TunnelState::Starting | TunnelState::Running | TunnelState::Backoff
        )
    }
}

/// How exposed a tunnel is.
///
/// The three answers are three different questions, and the last one is the
/// question the program **cannot** answer: the exposure of a `-R` tunnel is
/// decided on the **server**, and the server's `GatewayPorts` is a setting
/// the program cannot see.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Exposure {
    /// On this machine, and reachable from this machine only.
    Local,
    /// On this machine, and reachable from the network.
    OnTheNetwork,
    /// On the **server**: the server decides, and the program cannot see it.
    OnTheServer,
}

impl Exposure {
    /// The exposure of a tunnel of this kind, bound to this address.
    ///
    /// A `-R` tunnel is exposed on the **server** whatever its local bind
    /// says: its local bind is not a listener at all, so answering the
    /// question from it would answer a question nobody asked.
    pub fn of(kind: TunnelKind, bind: &str) -> Exposure {
        if kind == TunnelKind::Remote {
            return Exposure::OnTheServer;
        }
        match bind_kind(bind) {
            BindKind::Loopback => Exposure::Local,
            BindKind::Unspecified | BindKind::Other => Exposure::OnTheNetwork,
        }
    }

    /// Whether the tunnel is reachable from the network, as far as the
    /// program can tell.
    ///
    /// A `-R` tunnel is **not** answered here: the program cannot see the
    /// server's `GatewayPorts`, so it says [`Exposure::OnTheServer`] instead
    /// of a yes or a no.
    pub fn is_exposed(self) -> bool {
        matches!(self, Exposure::OnTheNetwork)
    }

    /// The exposure's own name, for a sentence.
    pub fn as_str(self) -> &'static str {
        match self {
            Exposure::Local => "local",
            Exposure::OnTheNetwork => "on the network",
            Exposure::OnTheServer => "on the server",
        }
    }
}

/// What the panel shows about one tunnel.
///
/// A **view** and not the tunnel itself: the panel reads a view, and a view
/// cannot be changed by accident, so a drawing that changed the state would
/// be a drawing that started a tunnel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TunnelView {
    /// The manager's name for it.
    pub id: TunnelId,
    /// The person's own name for it.
    pub name: String,
    /// Which kind it is.
    pub kind: TunnelKind,
    /// The host it rides.
    pub session: String,
    /// Where it has got to.
    pub state: TunnelState,
    /// The address it binds, resolved against the default.
    pub bind: String,
    /// The port it uses.
    pub port: u16,
    /// The reason of the last failure, if there was one.
    pub reason: Option<String>,
    /// Whether the tunnel is raised when the session opens.
    pub autostart: bool,
    /// Whether a failure of this tunnel closes the session.
    pub exit_on_failure: bool,
    /// How exposed the tunnel is.
    pub exposure: Exposure,
    /// Whether the server was asked to listen outside the loopback (`-R`).
    pub gateway_ports: bool,
    /// The host the **server** connects to, for `-R`.
    pub target_host: Option<String>,
    /// The port the **server** connects to, for `-R`.
    pub target_port: Option<u16>,
    /// The warning about the exposure, when the settings ask for it.
    pub warning: Option<String>,
    /// When it became running, if it is.
    pub running_since: Option<Instant>,
    /// When it failed, if it did.
    pub failed_since: Option<Instant>,
    /// How many **consecutive** failures it has had.
    ///
    /// It is the reconnect rule's counter, and the panel shows it: *the third
    /// attempt in eight minutes* is a fact a person can act on.
    pub attempts: u32,
}

/// What can go wrong when a tunnel is asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TunnelError {
    /// There is no tunnel with that id.
    Unknown(TunnelId),
    /// The parallel limit is already full.
    TooManyRunning {
        /// The limit, from `tunnels.max_parallel`.
        max: usize,
    },
    /// The bind is outside the loopback and the person did not confirm it.
    BindRefused {
        /// The address that was refused.
        bind: String,
        /// The sentence that says why.
        reason: String,
    },
    /// A tunnel with the same name, session, kind, bind and port is already
    /// there.
    Duplicate {
        /// The name that is taken.
        name: String,
        /// The session it is taken on.
        session: String,
    },
    /// The event cannot happen in the tunnel's current state.
    NotAllowed {
        /// The tunnel the event was about.
        id: TunnelId,
        /// The state it is in.
        state: TunnelState,
        /// What was being asked of it, as a phrase (*be started*, *fail*).
        event: &'static str,
    },
}

impl fmt::Display for TunnelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TunnelError::Unknown(id) => write!(f, "there is no tunnel with the id {}", id.0),
            TunnelError::TooManyRunning { max } => write!(
                f,
                "the parallel limit is {max} tunnels and it is already full"
            ),
            TunnelError::BindRefused { bind, reason } => write!(f, "{reason} (bind `{bind}`)"),
            TunnelError::Duplicate { name, session } => write!(
                f,
                "there is already a tunnel named `{name}` on `{session}` with the same bind and port"
            ),
            TunnelError::NotAllowed { id, state, event } => write!(
                f,
                "the tunnel {} is {} and cannot {event}",
                id.0,
                state.as_str()
            ),
        }
    }
}

impl std::error::Error for TunnelError {}

/// The settings the tunnels read.
///
/// They hold **no copy** of a default: a key that is absent falls back to the
/// schema's own value, through `Settings`' own readers, so a change of a
/// default in `defaults.rs` changes this without anything edited here.
///
/// The fields are **private**, and [`TunnelSettings::from_settings`] is the
/// only way to make one: a settings value that came from somewhere else would
/// be a second copy of a default, and the schema is the one place a number
/// comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TunnelSettings {
    default_bind: String,
    max_parallel: usize,
    expose_bind_warning: bool,
    reconnect: bool,
    reconnect_backoff_ms: u64,
    reconnect_max_backoff_ms: u64,
    metrics_window_s: u64,
}

impl TunnelSettings {
    /// The keys, read out of the schema.
    ///
    /// The schema's own range is the only place the **minimum** of
    /// `tunnels.max_parallel` lives: `Settings` clamps a value outside it
    /// with a warning, so the value that arrives here is already inside the
    /// range and this crate holds no second copy of the bound.
    pub fn from_settings(settings: &Settings) -> Self {
        Self {
            default_bind: settings.str_or_default("tunnels.default_bind").to_string(),
            max_parallel: settings.int_or_default("tunnels.max_parallel") as usize,
            expose_bind_warning: settings.bool_or_default("tunnels.expose_bind_warning"),
            reconnect: settings.bool_or_default("tunnels.reconnect"),
            reconnect_backoff_ms: unsigned(settings.int_or_default("tunnels.reconnect_backoff_ms")),
            reconnect_max_backoff_ms: unsigned(
                settings.int_or_default("tunnels.reconnect_max_backoff_ms"),
            ),
            metrics_window_s: unsigned(settings.int_or_default("tunnels.metrics_window_s")),
        }
    }

    /// `tunnels.default_bind` — the address a tunnel binds unless it names
    /// another one.
    pub fn default_bind(&self) -> &str {
        &self.default_bind
    }

    /// `tunnels.max_parallel` — how many tunnels are **at the same time**.
    pub fn max_parallel(&self) -> usize {
        self.max_parallel
    }

    /// `tunnels.expose_bind_warning` — whether a bind outside the loopback is
    /// warned about.
    pub fn expose_bind_warning(&self) -> bool {
        self.expose_bind_warning
    }

    /// `tunnels.reconnect` — whether a **transient** failure is retried at all.
    ///
    /// Off means every failure is **final**: the tunnel is `Failed` and stays
    /// there until the person starts it again.
    pub fn reconnect(&self) -> bool {
        self.reconnect
    }

    /// `tunnels.reconnect_backoff_ms` — the delay of the **first** retry.
    pub fn reconnect_backoff_ms(&self) -> u64 {
        self.reconnect_backoff_ms
    }

    /// `tunnels.reconnect_max_backoff_ms` — the **ceiling** of the delay.
    ///
    /// It is also the interval after which a tunnel that has been up is
    /// **stable**: the backoff starts again from the beginning.
    pub fn reconnect_max_backoff_ms(&self) -> u64 {
        self.reconnect_max_backoff_ms
    }

    /// `tunnels.metrics_window_s` — how many seconds of traffic the panel's
    /// sparkline holds.
    pub fn metrics_window_s(&self) -> u64 {
        self.metrics_window_s
    }

    /// The reconnect schedule these settings describe.
    ///
    /// The **jitter** is the specification's own number and it is written
    /// down **once**, in [`crate::retry::JITTER_FRACTION`] — there is
    /// no jitter key, so there is no setting to read.
    pub fn retry_schedule(&self) -> RetrySchedule {
        RetrySchedule::new(
            Duration::from_millis(self.reconnect_backoff_ms),
            Duration::from_millis(self.reconnect_max_backoff_ms),
            JITTER_FRACTION,
        )
    }
}

/// Reads an integer setting and answers it as an unsigned number.
///
/// The schema's ranges start at zero, so a negative value can only be a
/// hand-edited file — and a negative number of milliseconds is not a thing.
fn unsigned(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

/// One tunnel, as the manager holds it.
#[derive(Debug, Clone)]
struct Entry {
    spec: TunnelSpec,
    state: TunnelState,
    reason: Option<String>,
    running_since: Option<Instant>,
    failed_since: Option<Instant>,
    /// How many **consecutive** failures this tunnel has had.
    ///
    /// The number is the reconnect rule's own counter: it says which delay of
    /// the doubling series comes next, and it is **reset** when the tunnel has
    /// been up for a full capped interval — a tunnel that ran for five minutes
    /// is a tunnel that starts again from the beginning.
    attempts: u32,
}

impl Entry {
    /// Whether the tunnel has been up for a **full capped interval**.
    ///
    /// The interval is the schedule's ceiling (`tunnels.reconnect_max_backoff_ms`),
    /// and it is the same number as the longest delay the rule can wait: a tunnel
    /// that has been up that long is a tunnel whose backoff starts again from the
    /// beginning.
    ///
    /// A tunnel that was **never** up has not been up for any interval, and a
    /// tunnel that has been up for less than the interval has not been up for
    /// a *full* one.
    fn has_been_up_for_a_capped_interval(&self, now: Instant, schedule: RetrySchedule) -> bool {
        match self.running_since {
            Some(since) => now.saturating_duration_since(since) >= schedule.max,
            None => false,
        }
    }
}

/// The state machine.
///
/// It is **pure**: no socket, no thread, no clock. The time is an argument of
/// the calls that need it, so a test can move it and get the same answer every
/// run.
///
/// The ids are handed out by a counter the **clones share**, so a clone never
/// re-issues an id the original is about to hand out: the number a tunnel is
/// known by never names two tunnels.
#[derive(Debug, Clone)]
pub struct TunnelManager {
    settings: TunnelSettings,
    entries: Vec<Entry>,
    next_id: Arc<AtomicU64>,
    pending_closures: BTreeSet<String>,
}

impl TunnelManager {
    /// A manager with the given settings and no tunnels.
    pub fn new(settings: TunnelSettings) -> Self {
        Self {
            settings,
            entries: Vec::new(),
            next_id: Arc::new(AtomicU64::new(1)),
            pending_closures: BTreeSet::new(),
        }
    }

    /// The settings the manager was built with.
    pub fn settings(&self) -> &TunnelSettings {
        &self.settings
    }

    /// Adds a tunnel and gives it its id.
    ///
    /// A tunnel is added **pending**: nothing is opened here, because opening
    /// is the job of the thread that owns the connection, and a manager that
    /// opened a socket would be a manager that could not be tested.
    ///
    /// A tunnel that is **the same** as one that is already there — the same
    /// name, the same session, the same kind, the same bind, the same port
    /// and the same target — is **refused**: two rows the panel cannot tell
    /// apart are two rows a person cannot act on.
    pub fn add(&mut self, mut spec: TunnelSpec) -> Result<TunnelId, TunnelError> {
        if self
            .entries
            .iter()
            .any(|e| e.spec.is_the_same_tunnel_as(&spec))
        {
            return Err(TunnelError::Duplicate {
                name: spec.name.clone(),
                session: spec.session.clone(),
            });
        }
        let id = TunnelId(self.next_id.fetch_add(1, Ordering::Relaxed));
        spec.id = id;
        self.entries.push(Entry {
            spec,
            state: TunnelState::Pending,
            reason: None,
            running_since: None,
            failed_since: None,
            attempts: 0,
        });
        Ok(id)
    }

    /// Starts a tunnel.
    ///
    /// `confirmed` is the person's answer to "this bind is outside the
    /// loopback". The checks are in a fixed order, and the order is the rule:
    ///
    /// 1. the tunnel exists;
    /// 2. the tunnel **may be started** — a tunnel that is up is refused, so
    ///    that a second `start` cannot reset a tunnel that is carrying
    ///    traffic;
    /// 3. the **bind** is allowed — a refused bind **changes nothing**: the
    ///    tunnel stays pending, because a person who declined to expose a
    ///    tunnel to the network did not watch a tunnel fail, and a refusal is
    ///    **not** a failure, so it closes no session;
    /// 4. the **parallel limit** has room — a limit that is full is a
    ///    *refusal*, and the tunnel stays pending, because it was not the
    ///    tunnel that was wrong.
    pub fn start(&mut self, id: TunnelId, confirmed: bool) -> Result<(), TunnelError> {
        let Some(pos) = self.entries.iter().position(|e| e.spec.id == id) else {
            return Err(TunnelError::Unknown(id));
        };
        let state = self.entries[pos].state;
        if !state.may_be_started() {
            return Err(TunnelError::NotAllowed {
                id,
                state,
                event: "be started",
            });
        }
        let bind = self.entries[pos]
            .spec
            .effective_bind(self.settings.default_bind())
            .to_string();
        if let Err(reason) = bind_ok(&bind, confirmed) {
            return Err(TunnelError::BindRefused { bind, reason });
        }
        let max = self.settings.max_parallel();
        let in_use = slots_in_use(&self.entries, id);
        if in_use >= max {
            return Err(TunnelError::TooManyRunning { max });
        }
        let entry = &mut self.entries[pos];
        entry.state = TunnelState::Starting;
        entry.reason = None;
        entry.running_since = None;
        entry.failed_since = None;
        Ok(())
    }

    /// The tunnel is open: `Starting` becomes `Running`.
    ///
    /// The time is an argument, because the manager never reads a clock.
    ///
    /// The event is **refused** unless the tunnel is `Starting`: a report of
    /// "I am up" for a tunnel that was stopped, or for one that was never
    /// started, is a report about a tunnel that is not there — and it would
    /// hold a slot of the parallel limit.
    pub fn on_connected(&mut self, id: TunnelId, now: Instant) -> Result<(), TunnelError> {
        let Some(entry) = self.entries.iter_mut().find(|e| e.spec.id == id) else {
            return Err(TunnelError::Unknown(id));
        };
        if entry.state != TunnelState::Starting {
            return Err(TunnelError::NotAllowed {
                id,
                state: entry.state,
                event: "become running",
            });
        }
        entry.state = TunnelState::Running;
        entry.reason = None;
        entry.running_since = Some(now);
        Ok(())
    }

    /// The tunnel failed: the state becomes `Failed` or `Backoff`, and the
    /// **reason** is kept.
    ///
    /// The reason is kept because a panel that says *failed* without saying
    /// why sends the person to the wrong place — and because a tunnel that
    /// failed for the same reason twice is one the person has to know about.
    ///
    /// ## The classification is the rule
    ///
    /// * a **permanent** failure — authentication refused, the host key
    ///   changed, the bind refused, the port taken — goes to `Failed` and is
    ///   **not** retried: retrying a refused password every five minutes
    ///   locks accounts;
    /// * a **transient** failure goes to `Backoff` **when the reconnect is
    ///   on** (`tunnels.reconnect`), and to `Failed` when it is off — with
    ///   the reconnect off, **every** failure is final.
    ///
    /// ## The backoff's counter
    ///
    /// The counter of consecutive failures says which delay of the doubling
    /// series comes next, and it is **reset** when the tunnel has been up for
    /// a full capped interval: a tunnel that ran for five minutes starts
    /// again from the beginning, and does not inherit the delay of the
    /// failure before it.
    ///
    /// ## The time is an argument and it is **kept**
    ///
    /// The failure's own moment is a fact the panel shows, and the reconnect
    /// rule measures its backoff from it.
    ///
    /// The event is **refused** unless the tunnel is `Starting`, `Running` or
    /// `Backoff`: a failure that arrives after the person stopped the tunnel
    /// is the old listener dying, and with `exit_on_failure` it would close
    /// the session of a tunnel that was shut down on purpose.
    pub fn on_failure(
        &mut self,
        id: TunnelId,
        now: Instant,
        kind: FailureKind,
        reason: impl Into<String>,
    ) -> Result<(), TunnelError> {
        let Some(pos) = self.entries.iter().position(|e| e.spec.id == id) else {
            return Err(TunnelError::Unknown(id));
        };
        let state = self.entries[pos].state;
        if !state.may_fail() {
            return Err(TunnelError::NotAllowed {
                id,
                state,
                event: "fail",
            });
        }
        let reason = reason.into();
        let retrying = kind.may_be_retried() && self.settings.reconnect();
        let (session, closes) = {
            let entry = &mut self.entries[pos];
            if retrying {
                // The check comes **before** the moment is cleared: the
                // question is how long the tunnel had been up.
                let stable =
                    entry.has_been_up_for_a_capped_interval(now, self.settings.retry_schedule());
                entry.state = TunnelState::Backoff;
                entry.running_since = None;
                // The counter is reset when the tunnel has been up for a full
                // capped interval — and only then: a tunnel that failed
                // again after a second inherits the delay of the failure
                // before it.
                entry.attempts = if stable {
                    1
                } else {
                    entry.attempts.saturating_add(1)
                };
            } else {
                entry.state = TunnelState::Failed;
                entry.attempts = 0;
            }
            entry.reason = Some(reason);
            entry.failed_since = Some(now);
            (entry.spec.session.clone(), entry.spec.exit_on_failure)
        };
        // A tunnel that is **waiting** to be tried again has not failed for
        // good, so it closes nothing: the session is not a hostage of a
        // tunnel that is about to come back.
        if closes && !retrying {
            self.pending_closures.insert(session);
        }
        Ok(())
    }

    /// The delay before the next attempt of a tunnel that is in `Backoff`.
    ///
    /// The **random draw is an argument**: the jitter's number comes from the
    /// caller, so the two ends of the jitter's range are asked for and got,
    /// and a test never sleeps. A policy that drew the number itself could
    /// only be checked statistically.
    ///
    /// The answer is `None` for a tunnel that is not waiting — there is no
    /// delay before a tunnel that is not waiting for one.
    pub fn backoff_delay(&self, id: TunnelId, unit_random: f64) -> Option<Duration> {
        let entry = self.entries.iter().find(|e| e.spec.id == id)?;
        if entry.state != TunnelState::Backoff || entry.attempts == 0 {
            return None;
        }
        let schedule = self.settings.retry_schedule();
        // The first failure waits the **base**; every later one doubles it.
        Some(schedule.delay(entry.attempts - 1, unit_random))
    }

    /// How many **consecutive** failures the tunnel has had.
    ///
    /// It is the reconnect rule's counter and the panel shows it, because
    /// *the third attempt in eight minutes* is a fact a person can act on and
    /// *backoff* is not.
    pub fn attempts(&self, id: TunnelId) -> Option<u32> {
        self.entries
            .iter()
            .find(|e| e.spec.id == id)
            .map(|e| e.attempts)
    }

    /// The retry: a tunnel that is waiting is started again.
    ///
    /// This is the reconnect rule's door, and it is **not** [`Self::start`]:
    /// a tunnel in `Backoff` has already had its bind **confirmed**, and
    /// asking the person again for a confirmation they have already given
    /// would be a dialog nobody can answer.
    ///
    /// The parallel limit is checked, because the retry **starts** a tunnel:
    /// a limit that is full is a **refusal**, and a refusal changes nothing —
    /// the tunnel stays in `Backoff` and waits for its next turn.
    pub fn retry(&mut self, id: TunnelId) -> Result<(), TunnelError> {
        let Some(pos) = self.entries.iter().position(|e| e.spec.id == id) else {
            return Err(TunnelError::Unknown(id));
        };
        let state = self.entries[pos].state;
        if state != TunnelState::Backoff {
            return Err(TunnelError::NotAllowed {
                id,
                state,
                event: "be retried",
            });
        }
        let max = self.settings.max_parallel();
        if slots_in_use(&self.entries, id) >= max {
            return Err(TunnelError::TooManyRunning { max });
        }
        let entry = &mut self.entries[pos];
        entry.state = TunnelState::Starting;
        entry.reason = None;
        entry.running_since = None;
        entry.failed_since = None;
        Ok(())
    }

    /// The tunnel was stopped on purpose.
    ///
    /// Stopping is allowed from every state — it is the person's way of
    /// saying *not now* — and it is the first half of a **restart**: a
    /// stopped tunnel may be started again, and the caller closes the old
    /// listener in between.
    pub fn stop(&mut self, id: TunnelId) -> Result<(), TunnelError> {
        let Some(entry) = self.entries.iter_mut().find(|e| e.spec.id == id) else {
            return Err(TunnelError::Unknown(id));
        };
        entry.state = TunnelState::Stopped;
        entry.running_since = None;
        // A tunnel the person stopped on purpose starts again from the
        // beginning: its next failure is its **first** one.
        entry.attempts = 0;
        Ok(())
    }

    /// Removes a tunnel from the manager.
    ///
    /// The caller stops a tunnel that is up **before** it removes it — the
    /// manager opens and closes nothing — and a tunnel that is not there is an
    /// [`TunnelError::Unknown`], like every other call.
    pub fn remove(&mut self, id: TunnelId) -> Result<(), TunnelError> {
        let before = self.entries.len();
        self.entries.retain(|e| e.spec.id != id);
        if self.entries.len() == before {
            return Err(TunnelError::Unknown(id));
        }
        Ok(())
    }

    /// Where one tunnel has got to.
    pub fn state_of(&self, id: TunnelId) -> Option<TunnelState> {
        self.entries
            .iter()
            .find(|e| e.spec.id == id)
            .map(|e| e.state)
    }

    /// The view of one tunnel.
    pub fn view(&self, id: TunnelId) -> Option<TunnelView> {
        self.entries
            .iter()
            .find(|e| e.spec.id == id)
            .map(|e| self.view_of(e))
    }

    /// Every tunnel, in the order the ids were handed out.
    pub fn snapshot(&self) -> Vec<TunnelView> {
        self.entries.iter().map(|e| self.view_of(e)).collect()
    }

    /// The sessions whose tunnels failed and are set to close them.
    ///
    /// This is a **query** — the list stays until it is taken, so the panel
    /// can show it. A consumer that acts on it takes it with
    /// [`TunnelManager::take_sessions_to_close`], so that a session is closed
    /// **once** and not again by the next poll.
    pub fn sessions_to_close(&self) -> Vec<String> {
        self.pending_closures.iter().cloned().collect()
    }

    /// The sessions to close, and the list is **taken**.
    ///
    /// This is the door a consumer acts through: the list is emptied, so the
    /// same failure does not close the session again — and does not close the
    /// **new** session after the person has reconnected.
    ///
    /// The list holds every session **once**: two tunnels that failed on the
    /// same session are one session to close.
    pub fn take_sessions_to_close(&mut self) -> Vec<String> {
        let out: Vec<String> = self.pending_closures.iter().cloned().collect();
        self.pending_closures.clear();
        out
    }

    /// The view of one entry.
    fn view_of(&self, entry: &Entry) -> TunnelView {
        let bind = entry
            .spec
            .effective_bind(self.settings.default_bind())
            .to_string();
        let exposure = Exposure::of(entry.spec.kind, &bind);
        let warning = match exposure {
            Exposure::Local => None,
            Exposure::OnTheNetwork => self
                .settings
                .expose_bind_warning()
                .then(|| exposure_warning(&bind)),
            Exposure::OnTheServer => self
                .settings
                .expose_bind_warning()
                .then(|| remote_exposure_warning(entry.spec.gateway_ports)),
        };
        TunnelView {
            id: entry.spec.id,
            name: entry.spec.name.clone(),
            kind: entry.spec.kind,
            session: entry.spec.session.clone(),
            state: entry.state,
            bind,
            port: entry.spec.port,
            reason: entry.reason.clone(),
            autostart: entry.spec.autostart,
            exit_on_failure: entry.spec.exit_on_failure,
            exposure,
            gateway_ports: entry.spec.gateway_ports,
            target_host: entry.spec.target_host.clone(),
            target_port: entry.spec.target_port,
            warning,
            running_since: entry.running_since,
            failed_since: entry.failed_since,
            attempts: entry.attempts,
        }
    }
}

/// How many tunnels hold a slot of the parallel limit, **not counting** `id`.
///
/// The limit is on the tunnels that are **up**, and the tunnel that is being
/// started is not one of them — it is one that *will* be. Counting it would
/// refuse the tunnel that is filling the limit's own last place, and the
/// refusal would depend on the limit: with the limit 1 the only tunnel there
/// is could not be started again, and with the limit 2 it could.
fn slots_in_use(entries: &[Entry], id: TunnelId) -> usize {
    entries
        .iter()
        .filter(|e| e.spec.id != id && e.state.occupies_a_slot())
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_loopback_is_the_loopback() {
        let _watch = crate::stall::watch();
        assert!(is_loopback("127.0.0.1"));
        assert!(is_loopback("::1"));
        assert!(is_loopback("localhost"));
        assert!(!is_loopback("0.0.0.0"));
        assert!(!is_loopback("192.0.2.10"));
    }

    #[test]
    fn a_bind_outside_the_loopback_needs_a_confirmation() {
        let _watch = crate::stall::watch();
        assert!(bind_ok("127.0.0.1", false).is_ok());
        assert!(bind_ok("0.0.0.0", true).is_ok());
        let refused = bind_ok("0.0.0.0", false).unwrap_err();
        assert!(
            refused.contains("0.0.0.0"),
            "the reason names the bind: {refused}"
        );
    }

    /// The whole of `127.0.0.0/8` is the loopback.
    ///
    /// The rule is about the **address**, and not about the three spellings
    /// in a table: a rule that refused `127.0.0.2` with a sentence about *a
    /// service on the network* would be wrong about it.
    #[test]
    fn the_whole_of_the_loopback_range_is_the_loopback() {
        let _watch = crate::stall::watch();
        for bind in [
            "127.0.0.1",
            "127.0.0.2",
            "127.1.2.3",
            "127.255.255.254",
            "127.1",
            "::1",
            "::ffff:127.0.0.1",
            "LOCALHOST",
        ] {
            assert!(is_loopback(bind), "`{bind}` is the loopback");
        }
        for bind in ["0.0.0.0", "::", "192.0.2.10", "10.0.0.1", "1270.0.0.1"] {
            assert!(!is_loopback(bind), "`{bind}` is not the loopback");
        }
    }

    /// The empty bind is **unspecified**, and not the loopback.
    #[test]
    fn the_empty_bind_is_unspecified() {
        let _watch = crate::stall::watch();
        assert_eq!(bind_kind(""), BindKind::Unspecified);
        assert_eq!(bind_kind("   "), BindKind::Unspecified);
        assert!(!is_loopback(""));
        assert!(bind_ok("", false).is_err());
        assert!(bind_ok("", true).is_ok());
    }

    /// The parallel limit does not count the tunnel that is being started.
    ///
    /// The rule is checked on the **counting** and not through the manager,
    /// because the manager's own guard refuses a second `start` of a tunnel
    /// that is up — so the count would never be reached with the tunnel in
    /// question. The counting is a rule of its own and it is pinned here.
    #[test]
    fn the_parallel_limit_does_not_count_the_tunnel_being_started() {
        let _watch = crate::stall::watch();
        let mut first = TunnelSpec::new("logs", TunnelKind::Local, "web-1");
        first.id = TunnelId(1);
        let mut second = TunnelSpec::new("db", TunnelKind::Local, "db-1");
        second.id = TunnelId(2);
        let entries = vec![
            Entry {
                spec: first,
                state: TunnelState::Running,
                reason: None,
                running_since: None,
                failed_since: None,
                attempts: 0,
            },
            Entry {
                spec: second,
                state: TunnelState::Running,
                reason: None,
                running_since: None,
                failed_since: None,
                attempts: 0,
            },
        ];

        assert_eq!(
            slots_in_use(&entries, TunnelId(1)),
            1,
            "the tunnel that is being started is not one of the tunnels that are up"
        );
        assert_eq!(slots_in_use(&entries, TunnelId(2)), 1);
        assert_eq!(
            slots_in_use(&entries, TunnelId(99)),
            2,
            "a tunnel that is not there counts nobody"
        );
    }
}
