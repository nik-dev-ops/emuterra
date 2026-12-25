//! The `ProxyJump` chain — validated before the first connect.
//!
//! ## What is measured here
//!
//! The chain is a **graph**, and a graph has three ways of being wrong: it can
//! come back to itself, it can be deeper than the bound, and it can name a host
//! that cannot be resolved. All three are refused **before** the first
//! connection.
//!
//! Every host here is an **example name** and every address is from RFC 5737.

use std::path::Path;

use emuterra_sshconf::chain::{
    chain_text, validate_chain, ChainError, ConfigResolver, HostResolver,
};
use emuterra_sshconf::{resolve, ResolvedHost};

/// A config and the hosts it names.
struct Config {
    text: String,
}

impl Config {
    fn new(text: &str) -> Self {
        Self {
            text: text.to_string(),
        }
    }

    fn host(&self, alias: &str) -> ResolvedHost {
        resolve(
            &emuterra_sshconf::parse(&self.text, Path::new("t.conf")),
            alias,
        )
    }

    /// The **product's** resolver over this config — the same one the CLI and
    /// the window use, so the test cannot pass with a resolver the product
    /// does not have.
    fn resolver(&self) -> ConfigResolver {
        let parsed = emuterra_sshconf::parse(&self.text, Path::new("t.conf"));
        let opts = emuterra_sshconf::ResolveOpts::new(Path::new("."));
        ConfigResolver::new(parsed, opts)
    }
}

/// A resolver that cannot answer: the config could not be read.
struct Broken;

impl HostResolver for Broken {
    fn resolve(&self, _name: &str) -> Result<Option<ResolvedHost>, String> {
        Err("the ssh config could not be read".to_string())
    }
}

/// The chain of a config's host, with the given bound.
fn chain(cfg: &Config, alias: &str, max_depth: usize) -> Result<Vec<ResolvedHost>, ChainError> {
    let target = cfg.host(alias);
    validate_chain(&target, &cfg.resolver(), max_depth)
}

/// The aliases of a chain, in order.
fn aliases(chain: &[ResolvedHost]) -> Vec<String> {
    chain.iter().map(|h| h.alias.clone()).collect()
}

/// `ProxyJump a,b` — the chain is `a`, then `b`, then the host.
///
/// The order is the file's: `a` is dialled first, and `b` is reached
/// **through** `a`.
#[test]
fn the_chain_is_the_hops_in_order_and_the_host_last() {
    let cfg = Config::new(
        "Host bastion\n    HostName 192.0.2.10\n\
         Host middle\n    HostName 192.0.2.11\n\
         Host web\n    HostName 192.0.2.12\n    ProxyJump bastion, middle\n",
    );
    let chain = chain(&cfg, "web", 5).expect("the chain is valid");
    assert_eq!(aliases(&chain), ["bastion", "middle", "web"]);
}

/// An alias hop is resolved through **its own block**: the hop's host name,
/// user and port are the alias's.
#[test]
fn an_alias_hop_is_resolved_through_its_own_block() {
    let cfg = Config::new(
        "Host bastion\n    HostName 192.0.2.10\n    User deploy\n    Port 2222\n\
         Host web\n    ProxyJump bastion\n",
    );
    let chain = chain(&cfg, "web", 5).expect("the chain is valid");
    let hop = &chain[0];
    assert_eq!(hop.hostname, "192.0.2.10");
    assert_eq!(hop.user, "deploy");
    assert_eq!(hop.port, 2222);
}

/// A bare address is still matched against `Host` patterns in the config.
#[test]
fn a_bare_address_hop_uses_its_matching_host_block() {
    let cfg = Config::new(
        "Host 10.0.0.5\n    HostName bastion.example\n    User deploy\n    Port 2201\n    IdentityFile ~/.ssh/jump_key\n\
         Host web\n    ProxyJump 10.0.0.5\n",
    );
    let chain = chain(&cfg, "web", 5).expect("the chain is valid");
    let hop = &chain[0];
    assert_eq!(hop.hostname, "bastion.example");
    assert_eq!(hop.user, "deploy");
    assert_eq!(hop.port, 2201);
    assert_eq!(hop.identity_files, ["~/.ssh/jump_key"]);
}

/// A non-alias address still receives the file's wildcard host settings.
#[test]
fn a_bare_address_hop_uses_matching_wildcard_blocks() {
    let cfg = Config::new(
        "Host *\n    User deploy\n    Port 2201\n    IdentityFile ~/.ssh/jump_key\n\
         Host web\n    ProxyJump 10.0.0.5\n",
    );
    let chain = chain(&cfg, "web", 5).expect("the chain is valid");
    let hop = &chain[0];
    assert_eq!(hop.hostname, "10.0.0.5");
    assert_eq!(hop.user, "deploy");
    assert_eq!(hop.port, 2201);
    assert_eq!(hop.identity_files, ["~/.ssh/jump_key"]);
}

/// An explicit user and port override the matching address block only where named.
#[test]
fn a_user_and_port_address_hop_overrides_its_matching_host_block() {
    let cfg = Config::new(
        "Host 10.0.0.5\n    HostName bastion.example\n    User deploy\n    Port 2201\n    IdentityFile ~/.ssh/jump_key\n\
         Host web\n    ProxyJump root@10.0.0.5:2222\n",
    );
    let chain = chain(&cfg, "web", 5).expect("the chain is valid");
    let hop = &chain[0];
    assert_eq!(hop.hostname, "bastion.example");
    assert_eq!(hop.user, "root");
    assert_eq!(hop.port, 2222);
    assert_eq!(hop.identity_files, ["~/.ssh/jump_key"]);
}

/// Each address in a two-hop chain is resolved through the same config.
#[test]
fn a_two_hop_chain_resolves_each_bare_address_through_its_host_block() {
    let cfg = Config::new(
        "Host 10.0.0.5\n    HostName first.example\n    User first\n    Port 2205\n    IdentityFile ~/.ssh/first_key\n\
         Host 10.0.0.6\n    HostName second.example\n    User second\n    Port 2206\n    IdentityFile ~/.ssh/second_key\n    ProxyJump 10.0.0.5\n\
         Host web\n    ProxyJump 10.0.0.6\n",
    );
    let chain = chain(&cfg, "web", 5).expect("the chain is valid");
    assert_eq!(aliases(&chain), ["10.0.0.5", "10.0.0.6", "web"]);
    assert_eq!(chain[0].hostname, "first.example");
    assert_eq!(chain[0].user, "first");
    assert_eq!(chain[0].port, 2205);
    assert_eq!(chain[0].identity_files, ["~/.ssh/first_key"]);
    assert_eq!(chain[1].hostname, "second.example");
    assert_eq!(chain[1].user, "second");
    assert_eq!(chain[1].port, 2206);
    assert_eq!(chain[1].identity_files, ["~/.ssh/second_key"]);
}

/// The spelling wins over the alias: `ProxyJump deploy@bastion:2200` means
/// that user and that port, whatever the alias says.
#[test]
fn the_spelling_overrides_the_alias() {
    let cfg = Config::new(
        "Host bastion\n    HostName 192.0.2.10\n    User deploy\n    Port 2222\n\
         Host web\n    ProxyJump root@bastion:2200\n",
    );
    let chain = chain(&cfg, "web", 5).expect("the chain is valid");
    assert_eq!(chain[0].user, "root");
    assert_eq!(chain[0].port, 2200);
    assert_eq!(
        chain[0].hostname, "192.0.2.10",
        "the host name still comes from the alias"
    );
}

/// A hop that names **no** alias is a host name, used as it is written.
///
/// OpenSSH's rule: `ProxyJump 192.0.2.10` is a machine, not a name in the
/// config.
#[test]
fn a_hop_that_names_no_alias_is_a_host_name() {
    let cfg = Config::new("Host web\n    ProxyJump 192.0.2.10\n");
    let chain = chain(&cfg, "web", 5).expect("the chain is valid");
    assert_eq!(chain[0].hostname, "192.0.2.10");
    assert_eq!(chain[0].port, 22);
}

/// A chain that comes back to a host it has already gone through is refused.
///
/// The refusal happens **here**, before a single connection is made — the
/// cycle is a fact about the config, and a config that is wrong must not cost
/// a connection to find out.
#[test]
fn a_cycle_is_refused_before_any_connect() {
    let cfg = Config::new(
        "Host a\n    ProxyJump b\n\
         Host b\n    ProxyJump a\n",
    );
    let error = chain(&cfg, "a", 5).expect_err("the cycle is refused");
    let ChainError::Cycle(path) = error else {
        panic!("the refusal must name the cycle: {error:?}");
    };
    assert!(
        path.len() >= 2,
        "the path must show the hosts that were walked: {path:?}"
    );
    assert_eq!(
        path.first(),
        path.last(),
        "the path must end with the host that closed the cycle: {path:?}"
    );
}

/// The same cycle, one hop deeper: the alias's **own** `ProxyJump` points
/// back at the host it came from.
#[test]
fn an_alias_whose_own_chain_points_back_is_refused() {
    let cfg = Config::new(
        "Host bastion\n    ProxyJump web\n\
         Host web\n    ProxyJump bastion\n",
    );
    let error = chain(&cfg, "web", 5).expect_err("the cycle is refused");
    assert!(
        matches!(error, ChainError::Cycle(_)),
        "the refusal must be the cycle: {error:?}"
    );
}

/// A chain that is **not** a cycle is not refused for being one — the
/// mutation of the cycle test is a check that is not always true.
#[test]
fn a_chain_that_does_not_repeat_itself_is_accepted() {
    let cfg = Config::new(
        "Host a\n    HostName 192.0.2.10\n\
         Host b\n    HostName 192.0.2.11\n    ProxyJump a\n\
         Host c\n    HostName 192.0.2.12\n    ProxyJump b\n",
    );
    let chain = chain(&cfg, "c", 5).expect("the chain is valid");
    assert_eq!(aliases(&chain), ["a", "b", "c"]);
}

/// A cycle that does **not** include the host itself is still a cycle.
///
/// The chain `x → a → b → a` comes back to `a` without ever coming back to
/// `x`. The refusal must be the **cycle** and not the depth bound: the two
/// have two different remedies (a shorter chain and a shorter cycle), and a
/// chain that is a cycle must not be reported as "too deep".
///
/// This is also the test that catches the mutation of the visited set: with
/// the insert removed, `a` is never remembered, the chain grows until the
/// depth bound stops it — and the refusal is the **wrong** one.
#[test]
fn a_cycle_that_does_not_include_the_host_is_still_a_cycle() {
    let cfg = Config::new(
        "Host x\n    HostName 192.0.2.20\n    ProxyJump a\n\
         Host a\n    HostName 192.0.2.10\n    ProxyJump b\n\
         Host b\n    HostName 192.0.2.11\n    ProxyJump a\n",
    );
    let error = chain(&cfg, "x", 5).expect_err("the cycle is refused");
    assert!(
        matches!(error, ChainError::Cycle(_)),
        "the refusal must be the cycle and not the depth bound: {error:?}"
    );
}

/// Six hops with a bound of five: refused.
///
/// The bound is `ssh.jump_max_depth`, and the refusal says **which** bound —
/// a message that said "too deep" without the number would leave the reader
/// guessing which key to raise.
#[test]
fn a_chain_deeper_than_the_bound_is_refused() {
    let mut text = String::new();
    for i in 0..7 {
        text.push_str(&format!("Host h{i}\n    HostName 192.0.2.{i}\n"));
    }
    text.push_str("Host h6\n    ProxyJump h0,h1,h2,h3,h4,h5\n");
    let cfg = Config::new(&text);
    let error = chain(&cfg, "h6", 5).expect_err("the chain is too deep");
    assert_eq!(
        error,
        ChainError::TooDeep { depth: 6, max: 5 },
        "the refusal must name the depth and the bound"
    );
}

/// Five hops with a bound of five: accepted. The bound is a **limit**, not a
/// number of hops that are one too many.
#[test]
fn a_chain_of_exactly_the_bound_is_accepted() {
    let mut text = String::new();
    for i in 0..6 {
        text.push_str(&format!("Host h{i}\n    HostName 192.0.2.{i}\n"));
    }
    text.push_str("Host h5\n    ProxyJump h0,h1,h2,h3,h4\n");
    let cfg = Config::new(&text);
    let chain = chain(&cfg, "h5", 5).expect("the chain is valid");
    assert_eq!(chain.len(), 6, "five hops and the host itself");
}

/// A hop that names a host of the config that **cannot be resolved** is
/// refused — the chain is not continued with a guess.
#[test]
fn a_hop_that_cannot_be_resolved_is_refused() {
    let cfg = Config::new("Host web\n    ProxyJump bastion\n");
    let target = cfg.host("web");
    let error = validate_chain(&target, &Broken, 5).expect_err("the hop is refused");
    assert_eq!(error, ChainError::UnresolvableHop("bastion".to_string()));
}

/// The chain as the status bar shows it.
#[test]
fn the_chain_text_names_the_aliases_in_order() {
    let cfg = Config::new(
        "Host k8s-1\n    HostName 192.0.2.10\n\
         Host docker-1\n    HostName 192.0.2.11\n    ProxyJump k8s-1\n\
         Host host\n    HostName 192.0.2.12\n    ProxyJump docker-1\n",
    );
    let chain = chain(&cfg, "host", 5).expect("the chain is valid");
    assert_eq!(chain_text(&chain), "k8s-1 → docker-1 → host");
}

/// A host without a chain has a chain of one — itself.
#[test]
fn a_host_without_a_chain_has_a_chain_of_one() {
    let cfg = Config::new("Host web\n    HostName 192.0.2.12\n");
    let chain = chain(&cfg, "web", 5).expect("the chain is valid");
    assert_eq!(aliases(&chain), ["web"]);
    assert_eq!(chain_text(&chain), "web");
}

/// The literal hop and an **empty config** agree about the defaults.
///
/// Two places that answer "what is the default port" differently are two
/// answers, and a hop that names no alias would then be a hop with a port
/// nobody wrote.
#[test]
fn a_literal_hop_and_an_empty_config_agree() {
    let empty = resolve(&emuterra_sshconf::parse("", Path::new("t.conf")), "web");
    let literal = ResolvedHost::literal("web", None, None);
    assert_eq!(literal.port, empty.port);
    assert_eq!(literal.user, empty.user);
    assert_eq!(literal.known_hosts_files, empty.known_hosts_files);
    assert_eq!(literal.auth, empty.auth);
    assert_eq!(
        literal.strict_host_key_checking,
        empty.strict_host_key_checking
    );
    assert_eq!(literal.kex, empty.kex);
}
