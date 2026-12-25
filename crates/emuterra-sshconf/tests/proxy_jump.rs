//! `ProxyJump` — the chain of hops, read out of the config.
//!
//! ## What is here and what is not
//!
//! This file is about the **spelling**: how many hops, in which order, and
//! which of the `ProxyJump` lines is in force. The **expansion** — an alias
//! among the hops resolved through its own block, the cycle refused before the
//! first connect, the depth bound — belongs to `emuterra-core`'s chain builder
//! (`crates/emuterra-core/tests/chain_validation.rs`), because the resolver is
//! the core's business.
//!
//! Every host here is an **example name** and every address is from RFC 5737.

use std::path::Path;

use emuterra_sshconf::{parse_jump_hop, resolve, Diagnostic};

fn r(src: &str, alias: &str) -> emuterra_sshconf::ResolvedHost {
    resolve(&emuterra_sshconf::parse(src, Path::new("t.conf")), alias)
}

/// `ProxyJump a,b` — the hops, **in the order they are used**.
///
/// The order is the file's: the first hop is the one that is dialled first.
#[test]
fn the_hops_are_read_in_the_order_they_are_written() {
    let h = r("Host web\n    ProxyJump bastion, middle\n", "web");
    let hops: Vec<String> = h.proxy_jump.iter().map(|hop| hop.label()).collect();
    assert_eq!(hops, ["bastion", "middle"]);
}

/// The three parts of a hop: `user@host:port`.
#[test]
fn a_hop_names_a_user_a_host_and_a_port() {
    let hop = parse_jump_hop("deploy@bastion.example:2222").expect("the hop is read");
    assert_eq!(hop.user.as_deref(), Some("deploy"));
    assert_eq!(hop.host, "bastion.example");
    assert_eq!(hop.port, Some(2222));
}

/// A hop without a user and without a port takes both from the alias.
#[test]
fn a_hop_without_a_user_or_a_port_names_neither() {
    let hop = parse_jump_hop("bastion").expect("the hop is read");
    assert_eq!(hop.user, None);
    assert_eq!(hop.host, "bastion");
    assert_eq!(hop.port, None);
}

/// The **first** `@` is not the separator: the user may not contain one, but
/// the host may be read after the **last** one.
#[test]
fn the_user_is_the_part_before_the_last_at_sign() {
    let hop = parse_jump_hop("deploy@bastion.example").expect("the hop is read");
    assert_eq!(hop.user.as_deref(), Some("deploy"));
    assert_eq!(hop.host, "bastion.example");
}

/// An IPv6 address without brackets is a **host**, not a host and a port.
///
/// `::1` split at the last colon would be the host `::` and the port `1` —
/// which is a different machine, and the mistake would be silent.
#[test]
fn an_ipv6_address_without_brackets_is_a_host() {
    let hop = parse_jump_hop("2001:db8::1").expect("the hop is read");
    assert_eq!(hop.host, "2001:db8::1");
    assert_eq!(hop.port, None);
}

/// The bracketed form is read the way it is written.
#[test]
fn a_bracketed_address_may_carry_a_port() {
    let hop = parse_jump_hop("[2001:db8::1]:2222").expect("the hop is read");
    assert_eq!(hop.host, "2001:db8::1");
    assert_eq!(hop.port, Some(2222));
}

/// An alias among the hops keeps its **spelling** here; the expansion is the
/// chain builder's job and it happens against the whole config.
#[test]
fn an_alias_hop_keeps_its_name() {
    let h = r(
        "Host bastion\n    HostName 192.0.2.10\nHost web\n    ProxyJump bastion\n",
        "web",
    );
    assert_eq!(h.proxy_jump.len(), 1);
    assert_eq!(h.proxy_jump[0].host, "bastion");
    assert_eq!(
        h.proxy_jump[0].port, None,
        "the port comes from the alias, and the alias is not read here"
    );
}

/// `ProxyJump none` **clears** an inherited chain.
///
/// `ssh_config(5)`: "The value `none` can be used to clear an inherited
/// setting." The inherited chain comes from the `Host *` block, which is read
/// first — so a plain "first value wins" would keep the bastion and the
/// `none` would do nothing at all.
#[test]
fn none_clears_an_inherited_chain() {
    let h = r(
        "Host *\n    ProxyJump bastion\nHost web\n    ProxyJump none\n",
        "web",
    );
    assert!(
        h.proxy_jump.is_empty(),
        "`ProxyJump none` must clear the chain the `Host *` block set: {:?}",
        h.proxy_jump
    );
}

/// The clearing is **per host**: the `Host *` block still gives every other
/// host its bastion.
#[test]
fn the_clearing_does_not_reach_the_other_hosts() {
    let h = r(
        "Host *\n    ProxyJump bastion\nHost web\n    ProxyJump none\n",
        "db",
    );
    assert_eq!(h.proxy_jump.len(), 1);
    assert_eq!(h.proxy_jump[0].host, "bastion");
}

/// Two chains: the **first** one wins (the ordinary first-obtained-value rule).
#[test]
fn the_first_chain_wins() {
    let h = r(
        "Host web\n    ProxyJump first\n    ProxyJump second\n",
        "web",
    );
    let hops: Vec<String> = h.proxy_jump.iter().map(|hop| hop.label()).collect();
    assert_eq!(hops, ["first"]);
}

/// A `none` that comes **before** a chain wins over it: the `none` was
/// obtained first, and the first obtained value wins.
#[test]
fn a_none_before_a_chain_wins_over_it() {
    let h = r(
        "Host web\n    ProxyJump none\n    ProxyJump bastion\n",
        "web",
    );
    assert!(
        h.proxy_jump.is_empty(),
        "the `none` was obtained first: {:?}",
        h.proxy_jump
    );
}

/// A hop that cannot be read is a **diagnostic**, not a silent skip.
///
/// A chain the user believes is in force and is not is a fault.
#[test]
fn a_malformed_hop_is_reported() {
    let h = r("Host web\n    ProxyJump user@\n", "web");
    assert!(
        h.proxy_jump.is_empty(),
        "a hop that cannot be read is not a hop: {:?}",
        h.proxy_jump
    );
    assert!(
        h.diagnostics.iter().any(|d| matches!(
            d,
            Diagnostic::BadValue { directive, .. } if directive == "ProxyJump"
        )),
        "the diagnostic must name the directive: {:?}",
        h.diagnostics
    );
}

/// The value is taken **literally**.
#[test]
fn the_value_is_taken_literally() {
    let h = r("Host web\n    ProxyJump %h.jump\n", "web");
    assert_eq!(h.proxy_jump[0].host, "%h.jump");
}

/// `ProxyCommand` is read so that it can be **reported** as unsupported.
#[test]
fn a_proxy_command_is_read_and_not_ignored() {
    let h = r("Host web\n    ProxyCommand ssh -W %h:%p bastion\n", "web");
    assert_eq!(
        h.proxy_command.as_deref(),
        Some("ssh -W %h:%p bastion"),
        "the value is kept so that `emt show` can say that this build does not run it"
    );
}

/// A host without a `ProxyJump` has no chain — and no `ProxyCommand`.
#[test]
fn a_host_without_a_chain_has_none() {
    let h = r("Host web\n", "web");
    assert!(h.proxy_jump.is_empty());
    assert_eq!(h.proxy_command, None);
}
