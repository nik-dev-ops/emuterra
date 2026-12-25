//! The tunnel **model**: what a tunnel is, as data.
//!
//! ## Why a model and not a thread
//!
//! A tunnel is three things at once — a **specification** (what the person
//! asked for), a **state** (where it has got to) and a **runtime** (the
//! listener, the channel, the bytes). Only the third one touches the network.
//! The first two are the part a person looks at and the part a test can reach,
//! so they live here, apart from the network, and the state machine in
//! [`crate::state`] is the only thing that changes them.
//!
//! ## The three kinds
//!
//! * [`TunnelKind::Local`] — `-L`: a listener **on this machine** and a
//!   `direct-tcpip` channel to the server.
//! * [`TunnelKind::Remote`] — `-R`: the **server** listens and the channel
//!   arrives as `forwarded-tcpip`.
//! * [`TunnelKind::Dynamic`] — `-D`: a SOCKS5 proxy on this machine; the
//!   target is named by the client, not by the person.
//!
//! The letter is the **one** spelling of the kind, and it is the letter
//! OpenSSH uses, because a person reading `ssh -L` in a ticket and reading the
//! panel must not have to translate.

/// What kind of tunnel this is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TunnelKind {
    /// `-L` — a local listener, a `direct-tcpip` channel to the server.
    Local,
    /// `-R` — the server listens; the channel arrives as `forwarded-tcpip`.
    Remote,
    /// `-D` — a SOCKS5 proxy on this machine.
    Dynamic,
}

impl TunnelKind {
    /// The letter OpenSSH spells this kind with.
    ///
    /// It is a **fact of the protocol** and not a setting: a person who
    /// writes `-L` in a ticket and reads `L` in the panel is reading the
    /// same thing.
    pub fn letter(self) -> char {
        match self {
            TunnelKind::Local => 'L',
            TunnelKind::Remote => 'R',
            TunnelKind::Dynamic => 'D',
        }
    }

    /// The kind's own name, for a sentence.
    pub fn as_str(self) -> &'static str {
        match self {
            TunnelKind::Local => "local",
            TunnelKind::Remote => "remote",
            TunnelKind::Dynamic => "dynamic",
        }
    }
}

/// The name of a tunnel, in the manager.
///
/// The number is never re-used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TunnelId(pub u64);

impl TunnelId {
    /// The id a spec carries **before** the manager has given it one.
    ///
    /// A spec built by hand is not yet in the manager, so it has no id. `0`
    /// is never handed out, so `UNASSIGNED` can never name a real tunnel.
    pub const UNASSIGNED: TunnelId = TunnelId(0);
}

/// What a tunnel **is**, as the person asked for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TunnelSpec {
    /// The name the manager gave it — `UNASSIGNED` until the tunnel is added.
    pub id: TunnelId,
    /// The person's own name for it (`web-1` → `logs`).
    pub name: String,
    /// Which kind of tunnel it is.
    pub kind: TunnelKind,
    /// The **host** the tunnel rides: the alias of the session it belongs to.
    ///
    /// It is an **alias** and not a host name, because the alias is what the
    /// person sees in the panel and what the resolution understands.
    pub session: String,
    /// The address the local listener binds. Empty means "the default".
    pub bind: String,
    /// The local port (`-L`, `-D`) or the remote port the server is asked to
    /// listen on (`-R`). Zero means "the server chooses" (`-R` only).
    pub port: u16,
    /// The host the **server** connects to, for `-R`.
    pub target_host: Option<String>,
    /// The port the **server** connects to, for `-R`.
    pub target_port: Option<u16>,
    /// Whether the tunnel is raised when the session opens.
    pub autostart: bool,
    /// Whether a failure of this tunnel closes the **session**.
    pub exit_on_failure: bool,
    /// Whether the server may listen on an address other than the loopback.
    ///
    /// It is the **server's** setting and the program cannot see it, so this is
    /// the request, and the warning about it is ours.
    pub gateway_ports: bool,
}

impl TunnelSpec {
    /// A spec with the three things every tunnel has: a name, a kind and the
    /// host it rides.
    ///
    /// The rest is filled by the builder methods, because a struct literal
    /// with twelve fields is a struct literal nobody reads.
    pub fn new(name: impl Into<String>, kind: TunnelKind, session: impl Into<String>) -> Self {
        Self {
            id: TunnelId::UNASSIGNED,
            name: name.into(),
            kind,
            session: session.into(),
            bind: String::new(),
            port: 0,
            target_host: None,
            target_port: None,
            autostart: false,
            exit_on_failure: false,
            gateway_ports: false,
        }
    }

    /// The address the listener binds.
    pub fn with_bind(mut self, bind: impl Into<String>) -> Self {
        self.bind = bind.into();
        self
    }

    /// The local port (or the remote one, for `-R`).
    pub fn with_port(mut self, port: u16) -> Self {
        self.port = port;
        self
    }

    /// The host and the port the **server** connects to, for `-R`.
    pub fn with_target(mut self, host: impl Into<String>, port: u16) -> Self {
        self.target_host = Some(host.into());
        self.target_port = Some(port);
        self
    }

    /// The tunnel is raised when the session opens.
    pub fn with_autostart(mut self, autostart: bool) -> Self {
        self.autostart = autostart;
        self
    }

    /// A failure of this tunnel closes the session.
    pub fn with_exit_on_failure(mut self, exit_on_failure: bool) -> Self {
        self.exit_on_failure = exit_on_failure;
        self
    }

    /// The server may listen outside the loopback.
    pub fn with_gateway_ports(mut self, gateway_ports: bool) -> Self {
        self.gateway_ports = gateway_ports;
        self
    }

    /// Whether this spec is **the same tunnel** as `other`.
    ///
    /// The **identity** of a tunnel is its name, its session, its kind, its
    /// bind, its port and its target — the flags (`autostart`,
    /// `exit_on_failure`, `gateway_ports`) are not part of it, because a
    /// tunnel with the same name and the same port is the same tunnel with
    /// another setting.
    ///
    /// Two tunnels that are the same are **indistinguishable** in the panel:
    /// two rows with the same name, the same session and the same port, and
    /// nothing else to tell them apart. The manager refuses the second one.
    pub fn is_the_same_tunnel_as(&self, other: &TunnelSpec) -> bool {
        self.name == other.name
            && self.kind == other.kind
            && self.session == other.session
            && self.bind == other.bind
            && self.port == other.port
            && self.target_host == other.target_host
            && self.target_port == other.target_port
    }

    /// The default is the settings' (`tunnels.default_bind`), and it is passed
    /// in rather than read here, so this crate's model does not read the
    /// schema itself and the caller has one place to decide.
    pub fn effective_bind<'a>(&'a self, default_bind: &'a str) -> &'a str {
        if self.bind.is_empty() {
            default_bind
        } else {
            &self.bind
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_three_kinds_have_their_letters() {
        let _watch = crate::stall::watch();
        assert_eq!(TunnelKind::Local.letter(), 'L');
        assert_eq!(TunnelKind::Remote.letter(), 'R');
        assert_eq!(TunnelKind::Dynamic.letter(), 'D');
    }

    #[test]
    fn an_empty_bind_falls_back_to_the_default() {
        let _watch = crate::stall::watch();
        let spec = TunnelSpec::new("logs", TunnelKind::Local, "web-1");
        assert_eq!(spec.effective_bind("127.0.0.1"), "127.0.0.1");
        let spec = spec.with_bind("0.0.0.0");
        assert_eq!(spec.effective_bind("127.0.0.1"), "0.0.0.0");
    }

    #[test]
    fn the_unassigned_id_is_never_a_real_one() {
        let _watch = crate::stall::watch();
        assert_eq!(TunnelId::UNASSIGNED, TunnelId(0));
    }
}
