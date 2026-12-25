//! The `ProxyJump` chain, **connected**.
//!
//! ## What is measured here
//!
//! The chain is not a picture: two real fixture servers on the loopback, a
//! real key exchange on each hop, and the bytes of the target travelling
//! **through** the hop's `direct-tcpip` channel.
//!
//! Three claims, and each one has its own instrument:
//!
//! 1. **A two-hop chain authenticates on every hop** — the hop's server and
//!    the target's server each saw a connection, and the target's greeting
//!    arrived at the session.
//! 2. **A changed key on the hop stops the chain there** — the target's
//!    server saw **no** connection at all. The hop that failed is named in
//!    the error.
//! 3. **A cycle is refused before any connect** — no server is even raised,
//!    because the refusal is a fact about the config.
//!
//! Every address is the loopback and every host name is an example. The
//! fixture's **own** helpers are used for the keys, so this file names no
//! `russh` type — `emuterra-core` must not depend on `russh`, and a test
//! that names its types would need that edge.

use std::fs;
use std::sync::Arc;

mod support;

use emuterra_core::{connect_chain, ConnectError, WindowSize};
use emuterra_sshconf::chain::{validate_chain, ChainError, ConfigResolver};
use emuterra_sshconf::resolve_with;
use support::{load, read_greeting, Decider, Fixture, Provider, TempDir, GREETING};
use tokio::runtime::Runtime;

/// The passphrase of the encrypted key — the marker is checked so that it does
/// not leak into the log.
const PASSPHRASE: &str = "MARKER-SECRET-123";

/// The two-hop chain connects: **every** hop authenticates, and the target's
/// greeting arrives through the hop.
#[test]
fn a_two_hop_chain_authenticates_on_every_hop() {
    let runtime = Runtime::new().expect("a runtime");
    let fixture = Fixture::new("two-hops", &runtime);

    let chain = fixture.chain(5).expect("the chain is valid");
    assert_eq!(
        chain.len(),
        2,
        "the chain is the hop and the target: {:?}",
        chain.iter().map(|h| h.alias.clone()).collect::<Vec<_>>()
    );

    let provider = Arc::new(Provider {
        decider: Arc::new(Decider),
        passphrase: None,
    });
    let mut session =
        connect_chain(chain, WindowSize::default(), provider).expect("the chain connects");

    let text = read_greeting(&mut session);
    assert!(
        text.contains(GREETING),
        "the target's greeting must arrive through the hop: {text:?}"
    );
    assert!(
        fixture.hop.connections() >= 1,
        "the hop must have been dialled: {}",
        fixture.hop.connections()
    );
    assert!(
        fixture.target.connections() >= 1,
        "the target must have been dialled **through** the hop: {}",
        fixture.target.connections()
    );
}

/// An **encrypted** key on the **second** hop is opened with a passphrase.
///
/// The claim is that the passphrase works on **every** hop: the target of the
/// chain authenticates with an encrypted key, and the chain comes up. A
/// program that asked for a passphrase only on the first hop — or that used
/// the first hop's answer for the second — would fail here.
#[test]
fn an_encrypted_key_on_the_second_hop_is_opened() {
    let runtime = Runtime::new().expect("a runtime");
    let fixture = Fixture::with_encrypted_target("encrypted-target", &runtime, PASSPHRASE);

    let chain = fixture.chain(5).expect("the chain is valid");
    let provider = Arc::new(Provider {
        decider: Arc::new(Decider),
        passphrase: Some(PASSPHRASE.to_string()),
    });
    let mut session =
        connect_chain(chain, WindowSize::default(), provider).expect("the chain connects");

    let text = read_greeting(&mut session);
    assert!(
        text.contains(GREETING),
        "the target's greeting must arrive through the hop: {text:?}"
    );
}

/// A **changed** key on the hop stops the chain there: the target is never
/// dialled, and the error names the hop.
#[test]
fn a_changed_key_on_the_hop_stops_the_chain() {
    let runtime = Runtime::new().expect("a runtime");
    let fixture = Fixture::new("changed", &runtime);
    fixture.break_the_hop_key();

    let chain = fixture.chain(5).expect("the chain is valid");
    let provider = Arc::new(Provider {
        decider: Arc::new(Decider),
        passphrase: None,
    });
    let error = connect_chain(chain, WindowSize::default(), provider)
        .expect_err("a changed host key must not connect");

    let ConnectError::Hop { hop, detail } = &error else {
        panic!("the failure must name the hop: {error}");
    };
    assert_eq!(hop, "hop", "the hop that failed must be named: {error}");
    assert!(
        detail.to_lowercase().contains("changed"),
        "the detail must say what happened: {detail}"
    );
    assert_eq!(
        fixture.target.connections(),
        0,
        "the chain must stop at the hop: the target was dialled {} time(s)",
        fixture.target.connections()
    );
}

/// A cycle is refused **before** the first connect — and the refusal is a
/// fact about the config, so no server is raised at all.
#[test]
fn a_cycle_is_refused_before_any_connect() {
    let dir = TempDir::new("cycle");
    let config = dir.path("config");
    fs::write(
        &config,
        "Host a\n    HostName 192.0.2.10\n    ProxyJump b\n\
         Host b\n    HostName 192.0.2.11\n    ProxyJump a\n",
    )
    .expect("the config is written");

    let (parsed, opts) = load(&config);
    let resolver = ConfigResolver::new(parsed.clone(), opts.clone());
    let target = resolve_with(&parsed, "a", &opts);
    let error = validate_chain(&target, &resolver, 5).expect_err("the cycle is refused");
    assert!(
        matches!(error, ChainError::Cycle(_)),
        "the refusal must be the cycle: {error:?}"
    );
}
