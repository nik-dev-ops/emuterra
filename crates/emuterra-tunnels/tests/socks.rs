//! The **SOCKS5 codec** (RFC 1928 + RFC 1929), as tests.
//!
//! The byte strings here are written out **by hand from the RFCs**. They are
//! not built with the encoder: a test that builds its own input with the
//! code it checks proves only that the encoder agrees with itself.
//!
//! ```text
//! greeting  (RFC 1928 §3)   VER(1) NMETHODS(1) METHODS(NMETHODS)
//! method    (RFC 1928 §3)   VER(1) METHOD(1)
//! request   (RFC 1928 §4)   VER(1) CMD(1) RSV(1) ATYP(1) DST.ADDR DST.PORT(2)
//! reply     (RFC 1928 §6)   VER(1) REP(1) RSV(1) ATYP(1) BND.ADDR BND.PORT(2)
//! auth      (RFC 1929 §2)   VER(1) ULEN(1) UNAME(ULEN) PLEN(1) PASSWD(PLEN)
//! ```

use emuterra_tunnels::socks::{
    encode_auth_status, encode_method_choice, encode_reply, parse_auth, parse_greeting,
    parse_request, refused_request_status, unsupported_status, Bound, BoundAddr, Command,
    Credentials, Method, ReplyStatus, SocksError, Target, AUTH_VERSION, SOCKS_VERSION,
};

/// The source of the codec, for the purity check.
const SOURCE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/socks.rs");

/// The greeting of a client that offers *no authentication* and
/// *username/password*: `05 02 00 02`.
const GREETING: &[u8] = &[0x05, 0x02, 0x00, 0x02];

/// A `CONNECT` to the domain `example.com` on port 80:
/// `05 01 00 03 0b "example.com" 00 50`.
const REQUEST_DOMAIN: &[u8] = &[
    0x05, 0x01, 0x00, 0x03, 0x0b, b'e', b'x', b'a', b'm', b'p', b'l', b'e', b'.', b'c', b'o', b'm',
    0x00, 0x50,
];

/// A `CONNECT` to `192.0.2.10` on port 8080:
/// `05 01 00 01 c0 00 02 0a 1f 90`.
const REQUEST_V4: &[u8] = &[0x05, 0x01, 0x00, 0x01, 0xc0, 0x00, 0x02, 0x0a, 0x1f, 0x90];

/// A `CONNECT` to `2001:db8::1` on port 443:
/// `05 01 00 04 20 01 0d b8 00 00 00 00 00 00 00 00 00 00 01 01 bb`.
const REQUEST_V6: &[u8] = &[
    0x05, 0x01, 0x00, 0x04, 0x20, 0x01, 0x0d, 0xb8, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x01, 0x01, 0xbb,
];

/// RFC 1929's sub-negotiation for the user `alice` and the password
/// `s3cr3t`: `01 05 "alice" 06 "s3cr3t"`.
const AUTH: &[u8] = &[
    0x01, 0x05, b'a', b'l', b'i', b'c', b'e', 0x06, b's', b'3', b'c', b'r', b'3', b't',
];

/// The greeting is parsed, and the method is chosen from it.
#[test]
fn the_greeting_is_parsed_and_a_method_is_chosen() {
    let _watch = emuterra_tunnels::stall::watch();
    let (greeting, consumed) = parse_greeting(GREETING)
        .expect("the greeting is well formed")
        .expect("the greeting is complete");
    assert_eq!(consumed, 4, "the greeting is four bytes long");
    assert_eq!(greeting.methods.len(), 2);
    assert!(greeting.offers(Method::NoAuth));
    assert!(greeting.offers(Method::UserPass));
    assert!(!greeting.offers(Method::GssApi));

    // The method choice is `VER(1) METHOD(1)`.
    assert_eq!(encode_method_choice(Method::UserPass), vec![0x05, 0x02]);
    assert_eq!(encode_method_choice(Method::NoAuth), vec![0x05, 0x00]);
}

/// A truncated greeting asks for more bytes and **reads nothing past it**.
///
/// The greeting says it has two methods and one of them is there. The
/// parser must not take what is there and call it a greeting, and it must
/// not reach past the end of the buffer for the second one.
#[test]
fn a_truncated_greeting_asks_for_more_and_reads_nothing_past_it() {
    let _watch = emuterra_tunnels::stall::watch();
    let truncated = [0x05, 0x02, 0x00];
    assert!(
        parse_greeting(&truncated)
            .expect("a truncated greeting is not a fault")
            .is_none(),
        "a greeting that declares more methods than it sent needs more bytes"
    );

    // The same greeting with the trailing bytes: the parser must take the
    // two methods it declares and **not** the ones behind them.
    let mut with_trailing = truncated.to_vec();
    with_trailing.push(0x02);
    with_trailing.extend_from_slice(&[0xaa; 16]);
    let (greeting, consumed) = parse_greeting(&with_trailing)
        .expect("the greeting is well formed")
        .expect("the greeting is complete");
    assert_eq!(
        consumed, 4,
        "the parser stops at the methods it was promised"
    );
    assert_eq!(
        greeting.methods,
        vec![Method::NoAuth, Method::UserPass],
        "the bytes behind the greeting are not the greeting's"
    );
}

/// A version that is not the protocol's is **refused**, and the refusal
/// names the field.
#[test]
fn a_wrong_version_is_refused() {
    let _watch = emuterra_tunnels::stall::watch();
    let error =
        parse_greeting(&[0x04, 0x01, 0x00]).expect_err("a greeting of another version is refused");
    match &error {
        SocksError::Version {
            field,
            found,
            expected,
        } => {
            assert_eq!(*found, 0x04);
            assert_eq!(*expected, SOCKS_VERSION);
            assert!(
                field.contains("version"),
                "the field names the byte: {field}"
            );
        }
        other => panic!("a wrong version is a version refusal: {other:?}"),
    }
    assert_eq!(error.field(), "the greeting's version byte");

    // The request and the reply carry the same version byte, and the
    // sub-negotiation carries **its own** (RFC 1929: `VER = 0x01`).
    assert!(parse_request(&[0x04, 0x01, 0x00, 0x01]).is_err());
    assert!(parse_auth(&[0x05, 0x01, b'a']).is_err());
    assert_eq!(AUTH_VERSION, 0x01);
}

/// The three address kinds are parsed: an IPv4 address, a domain and an
/// IPv6 address.
#[test]
fn the_three_target_kinds_are_parsed() {
    let _watch = emuterra_tunnels::stall::watch();
    let (request, consumed) = parse_request(REQUEST_V4)
        .expect("the request is well formed")
        .expect("the request is complete");
    assert_eq!(consumed, 10, "an IPv4 request is ten bytes long");
    assert_eq!(request.command, Command::Connect);
    assert_eq!(request.target, Target::V4([192, 0, 2, 10]));
    assert_eq!(request.port, 8080);

    let (request, consumed) = parse_request(REQUEST_V6)
        .expect("the request is well formed")
        .expect("the request is complete");
    assert_eq!(consumed, 22, "an IPv6 request is twenty-two bytes long");
    assert_eq!(
        request.target,
        Target::V6([0x20, 0x01, 0x0d, 0xb8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1])
    );
    assert_eq!(request.port, 443);

    let (request, consumed) = parse_request(REQUEST_DOMAIN)
        .expect("the request is well formed")
        .expect("the request is complete");
    assert_eq!(consumed, 18, "the domain's own length says how long it is");
    assert_eq!(request.port, 80);
    // The name is kept as the **bytes the client sent**: a proxy that
    // resolved it here would leak the name to the local resolver.
    assert_eq!(
        request.target.as_domain(),
        Some(&b"example.com"[..]),
        "a domain target is a name, not an address"
    );
    assert!(request.target.as_v4().is_none());
}

/// A domain of length zero is refused: the RFC's domain field is the
/// length byte and the name, and a name of no bytes is not a name.
#[test]
fn a_domain_of_length_zero_is_refused() {
    let _watch = emuterra_tunnels::stall::watch();
    let error = parse_request(&[0x05, 0x01, 0x00, 0x03, 0x00, 0x00, 0x50])
        .expect_err("a domain of no bytes is refused");
    match &error {
        SocksError::ZeroLength { field } => {
            assert!(
                field.contains("domain"),
                "the field names the length: {field}"
            );
        }
        other => panic!("a zero length is a zero length refusal: {other:?}"),
    }
}

/// `BIND` and `UDP ASSOCIATE` are **parsed** and answered *command not
/// supported* — this proxy is a `CONNECT` proxy and nothing else.
#[test]
fn bind_and_udp_associate_parse_and_are_answered_not_supported() {
    let _watch = emuterra_tunnels::stall::watch();
    for (byte, name) in [(0x02u8, "bind"), (0x03u8, "udp associate")] {
        let mut request = REQUEST_V4.to_vec();
        request[1] = byte;
        let (parsed, _) = parse_request(&request)
            .expect("the request is well formed")
            .expect("the request is complete");
        assert_eq!(
            parsed.command,
            Command::from_byte(byte).expect("the command is one of the three"),
            "the {name} command is parsed and not refused by the parser"
        );
        assert_eq!(
            unsupported_status(parsed.command),
            Some(ReplyStatus::CommandNotSupported),
            "the {name} command is answered with 0x07"
        );
    }

    // The reply itself: `05 07 00 01 00 00 00 00 00 00`.
    let reply = encode_reply(ReplyStatus::CommandNotSupported, &Bound::unspecified());
    assert_eq!(
        reply,
        vec![0x05, 0x07, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
        "the reply is RFC 1928 §6's shape"
    );

    // `CONNECT` is served, so it has no "not supported" answer.
    assert_eq!(unsupported_status(Command::Connect), None);
}

/// RFC 1929's sub-negotiation is parsed, and the two lengths are checked
/// before the two fields are taken.
#[test]
fn the_auth_subnegotiation_is_parsed() {
    let _watch = emuterra_tunnels::stall::watch();
    let (credentials, consumed) = parse_auth(AUTH)
        .expect("the sub-negotiation is well formed")
        .expect("the sub-negotiation is complete");
    assert_eq!(consumed, 14, "the lengths say how long the two fields are");
    assert_eq!(credentials.username(), b"alice");
    assert_eq!(credentials.password(), b"s3cr3t");

    // Truncated: the user name is there and the password is not.
    assert!(
        parse_auth(&AUTH[..8])
            .expect("a truncated sub-negotiation is not a fault")
            .is_none(),
        "a sub-negotiation without its password needs more bytes"
    );
    // Truncated: the version and the length are there and the name is not.
    assert!(
        parse_auth(&AUTH[..2])
            .expect("a truncated sub-negotiation is not a fault")
            .is_none(),
        "a sub-negotiation without its user name needs more bytes"
    );

    // An empty user name and an empty password are refused: RFC 1929's
    // fields carry a user name and a password.
    let error = parse_auth(&[0x01, 0x00, 0x01, b'x']).expect_err("an empty user name is refused");
    assert_eq!(error.field(), "the user name's length");
    let error = parse_auth(&[0x01, 0x01, b'a', 0x00]).expect_err("an empty password is refused");
    assert_eq!(error.field(), "the password's length");
}

/// The password is **never** in the `Debug` output.
#[test]
fn the_password_is_not_in_the_debug_output() {
    let _watch = emuterra_tunnels::stall::watch();
    let (credentials, _) = parse_auth(AUTH)
        .expect("the sub-negotiation is well formed")
        .expect("the sub-negotiation is complete");
    let printed = format!("{credentials:?}");
    assert!(
        !printed.contains("s3cr3t"),
        "the password is not printed: {printed}"
    );
    assert!(
        printed.contains("«redacted»"),
        "the password says that it is redacted: {printed}"
    );
    // The user name is not a secret and is printed.
    assert!(
        printed.contains("alice"),
        "the user name is printed: {printed}"
    );

    // The same for a credential built by hand.
    let built = Credentials::new("bob", "MARKER-SECRET-123");
    let printed = format!("{built:?}");
    assert!(
        !printed.contains("MARKER-SECRET-123"),
        "the password is not printed: {printed}"
    );
}

/// Every refusal names the field it is about, so a front end does not have
/// to read English to tell two of them apart.
#[test]
fn every_refusal_names_its_field() {
    let _watch = emuterra_tunnels::stall::watch();
    let refusals = [
        parse_greeting(&[0x04, 0x00]).expect_err("a wrong version is refused"),
        parse_request(&[0x05, 0x01, 0x01, 0x01, 0, 0, 0, 0, 0, 0])
            .expect_err("a reserved byte that is not zero is refused"),
        parse_request(&[0x05, 0x01, 0x00, 0x09]).expect_err("an unknown type is refused"),
        parse_request(&[0x05, 0x09, 0x00, 0x01]).expect_err("an unknown command is refused"),
        parse_request(&[0x05, 0x01, 0x00, 0x03, 0x00]).expect_err("an empty domain is refused"),
        parse_auth(&[0x02, 0x01, b'a']).expect_err("a wrong auth version is refused"),
    ];
    for refusal in refusals {
        assert!(
            !refusal.field().is_empty(),
            "every refusal names its field: {refusal:?}"
        );
        assert!(
            refusal.to_string().contains(refusal.field()),
            "the sentence names the field the error names: {refusal}"
        );
    }
}

/// The reserved byte has to be zero: RFC 1928 §4 says `RSV RESERVED X'00'`.
#[test]
fn the_reserved_byte_has_to_be_zero() {
    let _watch = emuterra_tunnels::stall::watch();
    let error = parse_request(&[0x05, 0x01, 0x01, 0x01, 0, 0, 0, 0, 0, 0])
        .expect_err("a reserved byte that is not zero is refused");
    assert_eq!(error.field(), "the request's reserved byte");
    match error {
        SocksError::Reserved { found, .. } => assert_eq!(found, 0x01),
        other => panic!("a reserved byte is a reserved refusal: {other:?}"),
    }
}

/// An address type that is not one of the three is refused, and so is a
/// command that is not one of the three.
#[test]
fn an_unknown_address_type_is_refused() {
    let _watch = emuterra_tunnels::stall::watch();
    let error =
        parse_request(&[0x05, 0x01, 0x00, 0x09]).expect_err("an unknown address type is refused");
    assert_eq!(error.field(), "the address type byte");

    let error =
        parse_request(&[0x05, 0x09, 0x00, 0x01]).expect_err("an unknown command is refused");
    assert_eq!(error.field(), "the command byte");
}

/// A truncated request asks for more bytes — at every length of the three
/// kinds, and the answer is never a value.
#[test]
fn a_truncated_request_asks_for_more() {
    let _watch = emuterra_tunnels::stall::watch();
    for full in [REQUEST_V4, REQUEST_V6, REQUEST_DOMAIN] {
        for len in 0..full.len() {
            let answer = parse_request(&full[..len]).expect("a truncated request is not a fault");
            assert!(
                answer.is_none(),
                "a request cut at {len} of {} bytes needs more bytes",
                full.len()
            );
        }
    }
}

/// The reply is encoded the way RFC 1928 §6 writes it, byte for byte.
#[test]
fn the_reply_is_encoded_byte_for_byte() {
    let _watch = emuterra_tunnels::stall::watch();
    let bound = Bound {
        addr: BoundAddr::V4([192, 0, 2, 10]),
        port: 1080,
    };
    assert_eq!(
        encode_reply(ReplyStatus::Succeeded, &bound),
        vec![0x05, 0x00, 0x00, 0x01, 0xc0, 0x00, 0x02, 0x0a, 0x04, 0x38],
        "a successful reply names the bound address and the bound port"
    );

    let bound = Bound {
        addr: BoundAddr::V6([0x20, 0x01, 0x0d, 0xb8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]),
        port: 443,
    };
    let reply = encode_reply(ReplyStatus::HostUnreachable, &bound);
    assert_eq!(reply[0], 0x05, "the version byte");
    assert_eq!(reply[1], 0x04, "host unreachable is 0x04");
    assert_eq!(reply[2], 0x00, "the reserved byte is zero");
    assert_eq!(reply[3], 0x04, "an IPv6 bound address is ATYP 0x04");
    assert_eq!(reply.len(), 22, "an IPv6 reply is twenty-two bytes long");
}

/// The status of the sub-negotiation is encoded the way RFC 1929 writes it.
#[test]
fn the_auth_status_is_encoded_byte_for_byte() {
    let _watch = emuterra_tunnels::stall::watch();
    assert_eq!(encode_auth_status(true), vec![0x01, 0x00]);
    assert_eq!(encode_auth_status(false), vec![0x01, 0x01]);
}

/// The codec is **pure**: it opens no socket, spawns no thread, reads no
/// clock and awaits nothing.
///
/// The claim is checked on the codec's **own source** and not on the
/// manifest, because the claim is about the codec: a crate may grow a
/// dependency for its *client* (the SFTP crate grew `tokio` for exactly
/// that) and the codec must stay bytes.
#[test]
fn the_codec_is_pure() {
    let _watch = emuterra_tunnels::stall::watch();
    let source = std::fs::read_to_string(SOURCE).expect("the codec's own source");
    let code: String = source
        .lines()
        .map(|line| match line.find("//") {
            Some(at) => &line[..at],
            None => line,
        })
        .collect::<Vec<_>>()
        .join("\n");
    for forbidden in [
        "tokio",
        "async fn",
        "std::net",
        "std::thread",
        "std::time",
        "SystemTime",
        "Instant",
    ] {
        assert!(
            !code.contains(forbidden),
            "the codec is bytes and answers: it may not use `{forbidden}`"
        );
    }
}

/// SEC-A-8: a request for port 0 parses, and is answered `0x02`, never opened.
#[test]
fn a_request_for_port_zero_is_refused_and_never_opened() {
    let _watch = emuterra_tunnels::stall::watch();
    let mut bytes = REQUEST_V4.to_vec();
    let n = bytes.len();
    bytes[n - 2] = 0;
    bytes[n - 1] = 0;
    let (request, _) = parse_request(&bytes)
        .expect("a port 0 request is well formed")
        .expect("and complete");
    assert_eq!(request.port, 0);
    assert_eq!(
        refused_request_status(&request),
        Some(ReplyStatus::ConnectionNotAllowed),
        "port 0 is answered 0x02"
    );
    let (served, _) = parse_request(REQUEST_V4).unwrap().unwrap();
    assert_eq!(
        refused_request_status(&served),
        None,
        "a real port is served"
    );
}
