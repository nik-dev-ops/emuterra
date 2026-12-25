//! The **SOCKS5 codec** — RFC 1928 and RFC 1929.
//!
//! ## What this module is
//!
//! A **pure** codec. It opens no socket, spawns no thread, reads no clock and
//! pulls in no package: it turns **bytes** into values and values into bytes.
//! Everything a SOCKS5 server has to *decide* is therefore a decision a test
//! can reach without a network, and the crate's own test reads this file's
//! source to prove the rule (the same way `emuterra-sshfs`'s codec test does).
//!
//! ## The rule the whole module exists for
//!
//! **The codec never reads past its input.** Not "it does not usually" — it
//! does not *ever*: the length byte is read first, the length is checked
//! against the bytes that are actually there, and only then is the payload
//! taken. A truncated message is **not an error** — it is
//! [`Ok(None)`](Parse), the answer *"I need more bytes"* — and **nothing past
//! it is read**.
//!
//! The reason is not politeness. A SOCKS5 server reads whatever a client on
//! the network sends it, and a codec that indexed the domain bytes before it
//! had checked the length byte would read out of bounds on the very first
//! truncated packet. The fuzzer (`fuzz_socks`) is the instrument for that
//! claim, and a crash it finds becomes a test here first.
//!
//! ## The shapes the RFCs give
//!
//! ```text
//! greeting  (RFC 1928 §3)   VER(1) NMETHODS(1) METHODS(NMETHODS)
//! method    (RFC 1928 §3)   VER(1) METHOD(1)
//! request   (RFC 1928 §4)   VER(1) CMD(1) RSV(1) ATYP(1) DST.ADDR DST.PORT(2)
//! reply     (RFC 1928 §6)   VER(1) REP(1) RSV(1) ATYP(1) BND.ADDR BND.PORT(2)
//! auth      (RFC 1929 §2)   VER(1) ULEN(1) UNAME(ULEN) PLEN(1) PASSWD(PLEN)
//! ```
//!
//! `VER` is `0x05` in the greeting, the method choice, the request and the
//! reply; it is **`0x01`** in the RFC 1929 sub-negotiation, and a codec that
//! used the same byte for both would refuse every real client.
//!
//! ## `CONNECT` only
//!
//! This is a **proxy**, and a proxy that forwarded `BIND` or `UDP ASSOCIATE`
//! would be a service on the network. The two commands are **parsed** — a
//! server has to be able to *recognise* them to refuse them — and answered
//! `0x07` (*command not supported*). See [`unsupported_status`].
//!
//! ## The domain is a name, never an address
//!
//! A domain target is passed on **as a name**: resolving it here would leak
//! the name to the local resolver and connect to the wrong network. The codec
//! therefore keeps the domain as the **bytes the client sent** and never turns
//! it into an address.
//!
//! ## The password is never printed
//!
//! [`Credentials`] has a **hand-written** `Debug` that prints `«redacted»`
//! for the password. A derived one would put the password into a test
//! failure, a log line and a panic message.

use std::fmt;

/// The SOCKS version byte of RFC 1928 — the greeting, the method choice, the
/// request and the reply.
pub const SOCKS_VERSION: u8 = 0x05;

/// The sub-negotiation version byte of RFC 1929.
///
/// It is **not** [`SOCKS_VERSION`]: RFC 1929's own header says `VER = 0x01`,
/// and the two RFCs are separate documents that happen to sit next to each
/// other.
pub const AUTH_VERSION: u8 = 0x01;

/// The largest a domain name can be, in bytes.
///
/// It is the **length byte's own bound** (RFC 1928 §4: the domain's first
/// octet is its length), so the codec never has to refuse a length — the
/// wire format cannot express one.
pub const MAX_DOMAIN_LEN: usize = 255;

/// The largest a user name or a password can be, in bytes — the same rule
/// (RFC 1929 §2: `ULEN` and `PLEN` are one octet each).
pub const MAX_NAME_LEN: usize = 255;

/// What a parse answered.
///
/// `Ok(None)` means **"need more bytes"** — the message is truncated and the
/// caller reads more. It is not an error and it is not a parse: nothing past
/// the end of what was given was read.
///
/// The second half of the tuple is the number of bytes the value consumed,
/// so a caller can carry on at exactly that place.
pub type Parse<T> = Result<Option<(T, usize)>, SocksError>;

/// A refusal, and every refusal **names the field** it is about.
///
/// A front end cannot tell two refusals apart by reading English, so the
/// field is a **field of the error** and not a word in a sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SocksError {
    /// The version byte is not the one this protocol uses.
    Version {
        /// The field the byte is in.
        field: &'static str,
        /// The byte that was found.
        found: u8,
        /// The byte that was expected.
        expected: u8,
    },
    /// The reserved byte is not zero.
    Reserved {
        /// The field the byte is in.
        field: &'static str,
        /// The byte that was found.
        found: u8,
    },
    /// The address type is not one of the three RFC 1928 names.
    AddressType {
        /// The byte that was found.
        found: u8,
    },
    /// The command is not one of the three RFC 1928 commands.
    Command {
        /// The byte that was found.
        found: u8,
    },
    /// A length byte says zero, and the RFC's field has to carry something.
    ZeroLength {
        /// The field the length is in.
        field: &'static str,
    },
}

impl SocksError {
    /// The **field** the refusal is about.
    ///
    /// Every variant answers, so a caller can say *which* part of the message
    /// was wrong without matching on the variant.
    pub fn field(&self) -> &'static str {
        match self {
            SocksError::Version { field, .. } => field,
            SocksError::Reserved { field, .. } => field,
            SocksError::AddressType { .. } => "the address type byte",
            SocksError::Command { .. } => "the command byte",
            SocksError::ZeroLength { field } => field,
        }
    }
}

impl fmt::Display for SocksError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SocksError::Version {
                field,
                found,
                expected,
            } => write!(
                f,
                "{field} is 0x{found:02x} and this protocol speaks 0x{expected:02x}"
            ),
            SocksError::Reserved { field, found } => {
                write!(f, "{field} is 0x{found:02x} and it has to be zero")
            }
            SocksError::AddressType { found } => write!(
                f,
                "the address type byte is 0x{found:02x} and it is not ipv4, a domain or ipv6"
            ),
            SocksError::Command { found } => write!(
                f,
                "the command byte is 0x{found:02x} and it is not connect, bind or udp associate"
            ),
            SocksError::ZeroLength { field } => {
                write!(f, "{field} is zero and it has to carry something")
            }
        }
    }
}

impl std::error::Error for SocksError {}

/// One of the **methods** a client offers in its greeting (RFC 1928 §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Method {
    /// `0x00` — no authentication required.
    NoAuth,
    /// `0x01` — GSSAPI.
    GssApi,
    /// `0x02` — the username/password sub-negotiation of RFC 1929.
    UserPass,
    /// Anything else — a private method (`0x80`…`0xFF`) or a method this
    /// build does not know.
    Other(u8),
}

impl Method {
    /// The byte this method is on the wire.
    pub fn to_byte(self) -> u8 {
        match self {
            Method::NoAuth => 0x00,
            Method::GssApi => 0x01,
            Method::UserPass => 0x02,
            Method::Other(b) => b,
        }
    }

    /// The method a byte names.
    pub fn from_byte(b: u8) -> Method {
        match b {
            0x00 => Method::NoAuth,
            0x01 => Method::GssApi,
            0x02 => Method::UserPass,
            other => Method::Other(other),
        }
    }
}

/// The **greeting** a client sends (RFC 1928 §3): the version and the
/// methods it is willing to use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Greeting {
    /// The methods the client offers, in the order it offered them.
    pub methods: Vec<Method>,
}

impl Greeting {
    /// Whether the client offered the given method.
    pub fn offers(&self, method: Method) -> bool {
        self.methods.contains(&method)
    }
}

/// The **command** of a request (RFC 1928 §4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Command {
    /// `0x01` — connect to the target. The **only** command this proxy
    /// serves.
    Connect,
    /// `0x02` — bind. Parsed so it can be **refused**.
    Bind,
    /// `0x03` — UDP associate. Parsed so it can be **refused**.
    UdpAssociate,
}

impl Command {
    /// The byte this command is on the wire.
    pub fn to_byte(self) -> u8 {
        match self {
            Command::Connect => 0x01,
            Command::Bind => 0x02,
            Command::UdpAssociate => 0x03,
        }
    }

    /// The command a byte names.
    pub fn from_byte(b: u8) -> Option<Command> {
        match b {
            0x01 => Some(Command::Connect),
            0x02 => Some(Command::Bind),
            0x03 => Some(Command::UdpAssociate),
            _ => None,
        }
    }
}

/// The **address** of a request (RFC 1928 §4).
///
/// A domain is kept as the **bytes the client sent** and is never turned
/// into an address: a proxy that resolves it would leak the name to the
/// local resolver.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Target {
    /// An IPv4 address — four bytes.
    V4([u8; 4]),
    /// An IPv6 address — sixteen bytes.
    V6([u8; 16]),
    /// A domain name — the bytes, as sent.
    Domain(Vec<u8>),
}

impl Target {
    /// A domain target from a name.
    pub fn domain(name: impl Into<Vec<u8>>) -> Target {
        Target::Domain(name.into())
    }

    /// The domain's bytes, if this target is a domain.
    pub fn as_domain(&self) -> Option<&[u8]> {
        match self {
            Target::Domain(name) => Some(name),
            _ => None,
        }
    }

    /// The IPv4 bytes, if this target is an IPv4 address.
    pub fn as_v4(&self) -> Option<[u8; 4]> {
        match self {
            Target::V4(a) => Some(*a),
            _ => None,
        }
    }

    /// The IPv6 bytes, if this target is an IPv6 address.
    pub fn as_v6(&self) -> Option<[u8; 16]> {
        match self {
            Target::V6(a) => Some(*a),
            _ => None,
        }
    }
}

/// A **request** (RFC 1928 §4): the command, the address and the port.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// The command that was asked for.
    pub command: Command,
    /// The address that was asked for.
    pub target: Target,
    /// The port that was asked for.
    pub port: u16,
}

/// The **credentials** of RFC 1929's sub-negotiation.
///
/// The password is **never printed**: the `Debug` below is hand-written and
/// says `«redacted»`.
pub struct Credentials {
    username: Vec<u8>,
    password: zeroize::Zeroizing<Vec<u8>>,
}

impl Credentials {
    /// The credentials as the two byte strings they are.
    pub fn new(username: impl Into<Vec<u8>>, password: impl Into<Vec<u8>>) -> Credentials {
        Credentials {
            username: username.into(),
            password: zeroize::Zeroizing::new(password.into()),
        }
    }

    /// The user name's bytes.
    pub fn username(&self) -> &[u8] {
        &self.username
    }

    /// The user name as text, with the bytes that are not text shown as
    /// `U+FFFD`.
    pub fn username_lossy(&self) -> String {
        String::from_utf8_lossy(&self.username).into_owned()
    }

    /// The password's bytes.
    ///
    /// The caller compares them — in **constant time** — and does not print
    /// them.
    pub fn password(&self) -> &[u8] {
        &self.password
    }
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Credentials")
            .field("username", &self.username_lossy())
            .field("password", &"«redacted»")
            .finish()
    }
}

/// The **status** of a reply (RFC 1928 §6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReplyStatus {
    /// `0x00` — succeeded.
    Succeeded,
    /// `0x01` — general SOCKS server failure.
    GeneralFailure,
    /// `0x02` — connection not allowed by ruleset.
    ConnectionNotAllowed,
    /// `0x03` — network unreachable.
    NetworkUnreachable,
    /// `0x04` — host unreachable.
    HostUnreachable,
    /// `0x05` — connection refused.
    ConnectionRefused,
    /// `0x06` — TTL expired.
    TtlExpired,
    /// `0x07` — command not supported.
    CommandNotSupported,
    /// `0x08` — address type not supported.
    AddressTypeNotSupported,
}

impl ReplyStatus {
    /// The byte this status is on the wire.
    pub fn to_byte(self) -> u8 {
        match self {
            ReplyStatus::Succeeded => 0x00,
            ReplyStatus::GeneralFailure => 0x01,
            ReplyStatus::ConnectionNotAllowed => 0x02,
            ReplyStatus::NetworkUnreachable => 0x03,
            ReplyStatus::HostUnreachable => 0x04,
            ReplyStatus::ConnectionRefused => 0x05,
            ReplyStatus::TtlExpired => 0x06,
            ReplyStatus::CommandNotSupported => 0x07,
            ReplyStatus::AddressTypeNotSupported => 0x08,
        }
    }

    /// The status a byte names.
    pub fn from_byte(b: u8) -> Option<ReplyStatus> {
        Some(match b {
            0x00 => ReplyStatus::Succeeded,
            0x01 => ReplyStatus::GeneralFailure,
            0x02 => ReplyStatus::ConnectionNotAllowed,
            0x03 => ReplyStatus::NetworkUnreachable,
            0x04 => ReplyStatus::HostUnreachable,
            0x05 => ReplyStatus::ConnectionRefused,
            0x06 => ReplyStatus::TtlExpired,
            0x07 => ReplyStatus::CommandNotSupported,
            0x08 => ReplyStatus::AddressTypeNotSupported,
            _ => return None,
        })
    }
}

/// The **bound address** a reply carries (RFC 1928 §6).
///
/// A reply names an **address and a port** — the server's own, so a `BIND`
/// client can reach it. A domain is not a bound address: the RFC's reply
/// carries an IPv4 or an IPv6 address, and nothing else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Bound {
    /// The address.
    pub addr: BoundAddr,
    /// The port.
    pub port: u16,
}

/// The address of a [`Bound`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BoundAddr {
    /// An IPv4 address.
    V4([u8; 4]),
    /// An IPv6 address.
    V6([u8; 16]),
}

impl Bound {
    /// The bound address of a reply that carries no address: `0.0.0.0:0`.
    ///
    /// It is what the answer to a refused request carries, and it is the
    /// RFC's own "nothing" — not the loopback, which would name a host.
    pub fn unspecified() -> Bound {
        Bound {
            addr: BoundAddr::V4([0, 0, 0, 0]),
            port: 0,
        }
    }
}

/// Parse the **greeting** of RFC 1928 §3.
///
/// `VER(1) NMETHODS(1) METHODS(NMETHODS)`.
///
/// The length is read **before** the methods are taken: a greeting that
/// declares more methods than were sent is *need more bytes*, not a parse of
/// what is there.
pub fn parse_greeting(bytes: &[u8]) -> Parse<Greeting> {
    if bytes.len() < 2 {
        return Ok(None);
    }
    let version = bytes[0];
    if version != SOCKS_VERSION {
        return Err(SocksError::Version {
            field: "the greeting's version byte",
            found: version,
            expected: SOCKS_VERSION,
        });
    }
    let count = bytes[1] as usize;
    // The bound is checked before the payload exists.
    if bytes.len() < 2 + count {
        return Ok(None);
    }
    let methods = bytes[2..2 + count]
        .iter()
        .copied()
        .map(Method::from_byte)
        .collect();
    Ok(Some((Greeting { methods }, 2 + count)))
}

/// Parse the **sub-negotiation** of RFC 1929 §2.
///
/// `VER(1) ULEN(1) UNAME(ULEN) PLEN(1) PASSWD(PLEN)`.
///
/// The version is `0x01` — **not** RFC 1928's `0x05` — and both lengths
/// must carry something: RFC 1929's fields are a user name and a password,
/// and an empty one is not either.
pub fn parse_auth(bytes: &[u8]) -> Parse<Credentials> {
    if bytes.len() < 2 {
        return Ok(None);
    }
    let version = bytes[0];
    if version != AUTH_VERSION {
        return Err(SocksError::Version {
            field: "the sub-negotiation's version byte",
            found: version,
            expected: AUTH_VERSION,
        });
    }
    let ulen = bytes[1] as usize;
    if ulen == 0 {
        return Err(SocksError::ZeroLength {
            field: "the user name's length",
        });
    }
    // The bound is checked before the payload exists.
    if bytes.len() < 2 + ulen {
        return Ok(None);
    }
    let username = bytes[2..2 + ulen].to_vec();
    let plen_at = 2 + ulen;
    if bytes.len() < plen_at + 1 {
        return Ok(None);
    }
    let plen = bytes[plen_at] as usize;
    if plen == 0 {
        return Err(SocksError::ZeroLength {
            field: "the password's length",
        });
    }
    if bytes.len() < plen_at + 1 + plen {
        return Ok(None);
    }
    let password = zeroize::Zeroizing::new(bytes[plen_at + 1..plen_at + 1 + plen].to_vec());
    Ok(Some((
        Credentials { username, password },
        plen_at + 1 + plen,
    )))
}

/// Parse the **request** of RFC 1928 §4.
///
/// `VER(1) CMD(1) RSV(1) ATYP(1) DST.ADDR DST.PORT(2)`.
///
/// The reserved byte **has to be zero** (RFC 1928 §4: "RSV RESERVED
/// X'00'"), and a request that carries something else is refused — a byte
/// this protocol does not use is a byte a peer may be using to mean
/// something else.
pub fn parse_request(bytes: &[u8]) -> Parse<Request> {
    if bytes.len() < 4 {
        return Ok(None);
    }
    let version = bytes[0];
    if version != SOCKS_VERSION {
        return Err(SocksError::Version {
            field: "the request's version byte",
            found: version,
            expected: SOCKS_VERSION,
        });
    }
    let command = match Command::from_byte(bytes[1]) {
        Some(command) => command,
        None => {
            return Err(SocksError::Command { found: bytes[1] });
        }
    };
    if bytes[2] != 0 {
        return Err(SocksError::Reserved {
            field: "the request's reserved byte",
            found: bytes[2],
        });
    }
    let atyp = bytes[3];
    let (target, port, consumed) = match atyp {
        0x01 => {
            // IPv4: four bytes of address and two of port.
            if bytes.len() < 10 {
                return Ok(None);
            }
            let mut addr = [0u8; 4];
            addr.copy_from_slice(&bytes[4..8]);
            let port = u16::from_be_bytes([bytes[8], bytes[9]]);
            (Target::V4(addr), port, 10)
        }
        0x04 => {
            // IPv6: sixteen bytes of address and two of port.
            if bytes.len() < 22 {
                return Ok(None);
            }
            let mut addr = [0u8; 16];
            addr.copy_from_slice(&bytes[4..20]);
            let port = u16::from_be_bytes([bytes[20], bytes[21]]);
            (Target::V6(addr), port, 22)
        }
        0x03 => {
            // A domain: the length byte, then the name, then the port.
            if bytes.len() < 5 {
                return Ok(None);
            }
            let len = bytes[4] as usize;
            if len == 0 {
                return Err(SocksError::ZeroLength {
                    field: "the domain's length",
                });
            }
            if bytes.len() < 5 + len + 2 {
                return Ok(None);
            }
            let name = bytes[5..5 + len].to_vec();
            let port = u16::from_be_bytes([bytes[5 + len], bytes[6 + len]]);
            (Target::Domain(name), port, 7 + len)
        }
        other => {
            return Err(SocksError::AddressType { found: other });
        }
    };
    Ok(Some((
        Request {
            command,
            target,
            port,
        },
        consumed,
    )))
}

/// The status a command that is **not served** is answered with.
///
/// `CONNECT` is served; `BIND` and `UDP ASSOCIATE` are **parsed** (a server
/// has to recognise them to refuse them) and answered
/// [`ReplyStatus::CommandNotSupported`] — `0x07`, the RFC's own byte.
///
/// A proxy that forwarded a `BIND` would be a service on the network, so the
/// answer is not "try again" and not "no such host": it is *this proxy does
/// not do that*.
pub fn unsupported_status(command: Command) -> Option<ReplyStatus> {
    match command {
        Command::Connect => None,
        Command::Bind | Command::UdpAssociate => Some(ReplyStatus::CommandNotSupported),
    }
}

/// The status a **request** is answered with when it is not served at all.
///
/// A request for **port 0** is never opened (SEC-A-8): port 0 is not a
/// listening port, and a forwarder that opened it would hand the target
/// network's stack the choice. The answer is
/// [`ReplyStatus::ConnectionNotAllowed`] — `0x02`, *not allowed by ruleset*.
/// A command that is not `CONNECT` is answered by [`unsupported_status`].
pub fn refused_request_status(request: &Request) -> Option<ReplyStatus> {
    if let Some(status) = unsupported_status(request.command) {
        return Some(status);
    }
    if request.port == 0 {
        return Some(ReplyStatus::ConnectionNotAllowed);
    }
    None
}

/// Encode the **method choice** of RFC 1928 §3: `VER(1) METHOD(1)`.
pub fn encode_method_choice(method: Method) -> Vec<u8> {
    vec![SOCKS_VERSION, method.to_byte()]
}

/// Encode the **status of the sub-negotiation** of RFC 1929 §2:
/// `VER(1) STATUS(1)`, with `STATUS` `0x00` for success and `0x01` for
/// failure.
///
/// The version byte is RFC 1929's `0x01` — the one the client is waiting
/// for.
pub fn encode_auth_status(success: bool) -> Vec<u8> {
    vec![AUTH_VERSION, u8::from(!success)]
}

/// Encode the **reply** of RFC 1928 §6:
/// `VER(1) REP(1) RSV(1) ATYP(1) BND.ADDR BND.PORT(2)`.
pub fn encode_reply(status: ReplyStatus, bound: &Bound) -> Vec<u8> {
    let mut out = Vec::with_capacity(22);
    out.push(SOCKS_VERSION);
    out.push(status.to_byte());
    out.push(0x00);
    match bound.addr {
        BoundAddr::V4(addr) => {
            out.push(0x01);
            out.extend_from_slice(&addr);
        }
        BoundAddr::V6(addr) => {
            out.push(0x04);
            out.extend_from_slice(&addr);
        }
    }
    out.extend_from_slice(&bound.port.to_be_bytes());
    out
}
