//! The `ProxyJump` chain — resolved and **validated before the first connect**.
//!
//! ## Why this lives in `emuterra-sshconf` and not in `emuterra-core`
//!
//! The chain builder belongs in `emuterra-core` (`chain.rs`), and it is
//! **re-exported** there — `emuterra_core::chain::validate_chain` — so that
//! API exists. The **implementation** is here, and the reason
//! is a measured one: the chain is a question about the **config** (which
//! hosts, which order, is there a cycle), and the CLI has to answer it **in
//! the fast build**.
//!
//! `emuterra-core` is behind the CLI's `trust` feature, because it carries the
//! SSH stack and the credential store (`crates/emuterra-cli/Cargo.toml`). A
//! `emt connect --dry-run` that only validates a chain must not drag
//! `russh` and the keyring into a build that is measured at **47** packages
//! against a bound of **58** (`crates/emuterra-cli/tests/budget.rs`). Putting
//! the question in the crate that owns the config answers it without moving a
//! single package.
//!
//! ## The three rules
//!
//! 1. **A hop that names an alias is expanded** through the same resolver the
//!    host itself was resolved with — the alias's own `HostName`, `User` and
//!    `Port` are the hop's, and the spelling overrides them (`user@host:port`).
//! 2. **A hop that names no alias is a host name**, used as it is written —
//!    OpenSSH's rule, and the reason `ProxyJump 192.0.2.10` works.
//! 3. **A chain that comes back to a host it has already gone through is
//!    refused**, and so is a chain deeper than the bound — **before** the
//!    first connection is made, so a cycle costs no connection at all.

use std::fmt;

use crate::defaults;
use crate::parser::is_concrete_alias;
use crate::resolve::{resolve_with, JumpHop, ResolvedHost};
use crate::{ParsedConfig, ResolveOpts};

/// Why a chain is refused.
///
/// A **named** enum and not a string: the caller has to tell a cycle from a
/// chain that is too deep from a hop it cannot resolve, because the three
/// have three different remedies (shorten the chain, raise the bound, fix the
/// name). A message in English would make the caller match on English.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChainError {
    /// The chain comes back to a host it has already gone through.
    ///
    /// The list is the hosts **in the order they were visited**, ending with
    /// the one that closed the cycle — so the message can be read as the path
    /// that was walked.
    Cycle(Vec<String>),
    /// The chain is deeper than the bound allows.
    TooDeep {
        /// How many hops the chain has.
        depth: usize,
        /// The bound it crossed.
        max: usize,
    },
    /// A hop names an alias that could not be resolved.
    UnresolvableHop(String),
}

impl fmt::Display for ChainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ChainError::Cycle(path) => write!(
                f,
                "the chain comes back to a host it has already gone through: {}",
                path.join(" → ")
            ),
            ChainError::TooDeep { depth, max } => write!(
                f,
                "the chain is {depth} hops deep and the bound is {max} \
                 (ssh.jump_max_depth)"
            ),
            ChainError::UnresolvableHop(name) => {
                write!(f, "the hop `{name}` could not be resolved")
            }
        }
    }
}

impl std::error::Error for ChainError {}

/// How a name of the config is resolved into a host.
///
/// ## Why a trait and not a function pointer
///
/// The chain builder must be testable **without a config file**, and the
/// answer it needs from the config is one question: *is this name a host of
/// the config, and what does it resolve to?* A trait says that question; a
/// `&dyn Fn` would say it too, and the trait is the one that can grow a
/// second answer (`ConfigResolver` is the only implementation in the product).
pub trait HostResolver {
    /// Resolves a name.
    ///
    /// * `Ok(Some(host))` — the name **is** a host of the config, and this is
    ///   what it resolves to.
    /// * `Ok(None)` — the name is not a concrete alias. `resolve_unaliased`
    ///   then gives a config-backed resolver a chance to apply wildcard blocks.
    /// * `Err(reason)` — the name is recognized but could not be resolved.
    ///   The chain is refused rather than continued with a guess.
    fn resolve(&self, name: &str) -> Result<Option<ResolvedHost>, String>;

    /// Resolves a name that is not a concrete alias through broader config
    /// patterns such as `Host *`. Resolvers without a config keep the literal
    /// fallback by returning `Ok(None)`.
    fn resolve_unaliased(&self, _name: &str) -> Result<Option<ResolvedHost>, String> {
        Ok(None)
    }
}

/// The blanket implementation for a closure, so that a test can answer the
/// question with a table and the product can answer it with the config.
impl<F> HostResolver for F
where
    F: Fn(&str) -> Result<Option<ResolvedHost>, String>,
{
    fn resolve(&self, name: &str) -> Result<Option<ResolvedHost>, String> {
        self(name)
    }
}

/// The resolver that reads the **config**.
///
/// It answers the question once — "which names are hosts of the config?" —
/// and then resolves each of them with the same resolver the host itself was
/// resolved with, so a hop and the host it names cannot disagree about what
/// `HostName` means.
pub struct ConfigResolver {
    parsed: ParsedConfig,
    opts: ResolveOpts,
    /// The concrete names of the config — the patterns that are not globs and
    /// not negations (`is_concrete_alias`, the same rule `emt hosts`
    /// uses).
    aliases: Vec<String>,
}

impl ConfigResolver {
    pub fn new(parsed: ParsedConfig, opts: ResolveOpts) -> Self {
        let aliases = parsed
            .scan_all(&opts)
            .hosts
            .iter()
            .flat_map(|block| block.patterns.iter())
            .filter(|pattern| is_concrete_alias(pattern))
            .cloned()
            .collect();
        Self {
            parsed,
            opts,
            aliases,
        }
    }

    /// The names of the config that are hosts, in the order they were read.
    pub fn aliases(&self) -> &[String] {
        &self.aliases
    }
}

impl HostResolver for ConfigResolver {
    fn resolve(&self, name: &str) -> Result<Option<ResolvedHost>, String> {
        if !self.aliases.iter().any(|alias| alias == name) {
            // Not a host of the config: a host name, used as it is written.
            return Ok(None);
        }
        Ok(Some(resolve_with(&self.parsed, name, &self.opts)))
    }

    fn resolve_unaliased(&self, name: &str) -> Result<Option<ResolvedHost>, String> {
        // `resolve_with` walks the same parsed stream as for a concrete alias,
        // so wildcard and other matching Host blocks apply to a typed address.
        Ok(Some(resolve_with(&self.parsed, name, &self.opts)))
    }
}

/// The chain of a host, **in the order the hops are used**.
///
/// The last element is the host itself; the ones before it are the hops.
/// A host without a `ProxyJump` has a chain of one.
///
/// ## What is checked, and **when**
///
/// Everything is checked **here**, before a single connection is made:
///
/// * a chain that comes back to a host it has already gone through is a
///   [`ChainError::Cycle`];
/// * a chain deeper than `max_depth` is a [`ChainError::TooDeep`];
/// * a hop that names a host of the config which cannot be resolved is a
///   [`ChainError::UnresolvableHop`].
///
/// A cycle that is only discovered while connecting has already opened a
/// session to every hop before it.
pub fn validate_chain(
    target: &ResolvedHost,
    resolver: &dyn HostResolver,
    max_depth: usize,
) -> Result<Vec<ResolvedHost>, ChainError> {
    let mut chain: Vec<ResolvedHost> = Vec::new();
    // The hosts the chain has gone through, **in the order they were
    // visited**. The target is the first one: a chain that comes back to the
    // host it started from is the cycle everybody writes by accident.
    let mut visited: Vec<String> = vec![identity(target)];
    expand(target, resolver, max_depth, &mut chain, &mut visited, 0)?;
    chain.push(target.clone());
    Ok(chain)
}

/// The hops of `host`, expanded — each hop's own hops come **before** it.
///
/// The order is the file's: `ProxyJump a,b` means `a` is dialled first, then
/// `b` through `a`. A hop that has hops of its own puts them in front of
/// itself, because the connection to it is made **through** them.
fn expand(
    host: &ResolvedHost,
    resolver: &dyn HostResolver,
    max_depth: usize,
    chain: &mut Vec<ResolvedHost>,
    visited: &mut Vec<String>,
    path_depth: usize,
) -> Result<(), ChainError> {
    for hop in &host.proxy_jump {
        // The **recursion guard**: the path is already longer than the bound.
        //
        // The visited set is what catches a cycle, and it is checked below —
        // but the guard is what keeps a chain that the visited set did not
        // catch (a cycle among the hops of a hop) from eating the stack. The
        // path is never shorter than the chain, so the bound that holds for
        // the path holds for the chain too.
        if path_depth + 1 > max_depth {
            return Err(ChainError::TooDeep {
                depth: path_depth + 1,
                max: max_depth,
            });
        }
        let resolved = resolve_hop(hop, resolver)?;
        let id = identity(&resolved);
        if visited.contains(&id) {
            let mut path = visited.clone();
            path.push(id);
            return Err(ChainError::Cycle(path));
        }
        // The hop is **remembered before** its own hops are expanded: the
        // chain that comes back to it has to find it there, and a hop that
        // was only remembered after its subtree would let the cycle through.
        visited.push(id.clone());
        // The hop's own hops are expanded **before** the hop itself is put in
        // the chain: the connection to the hop is made through them.
        expand(
            &resolved,
            resolver,
            max_depth,
            chain,
            visited,
            path_depth + 1,
        )?;
        // The **chain's** own bound: the hops of the subtree are in it too, so
        // the chain can be longer than the path that reached this hop.
        if chain.len() + 1 > max_depth {
            return Err(ChainError::TooDeep {
                depth: chain.len() + 1,
                max: max_depth,
            });
        }
        chain.push(resolved);
    }
    Ok(())
}

/// The host a hop names.
///
/// An alias is expanded through the resolver; other names are offered to the
/// config's broader patterns before they fall back to their literal spelling.
fn resolve_hop(hop: &JumpHop, resolver: &dyn HostResolver) -> Result<ResolvedHost, ChainError> {
    match resolver.resolve(&hop.host) {
        Ok(Some(host)) => Ok(apply_hop_overrides(hop, host)),
        Ok(None) => match resolver.resolve_unaliased(&hop.host) {
            Ok(Some(host)) => Ok(apply_hop_overrides(hop, host)),
            Ok(None) => Ok(ResolvedHost::literal(
                &hop.host,
                hop.user.as_deref(),
                hop.port,
            )),
            Err(_) => Err(ChainError::UnresolvableHop(hop.host.clone())),
        },
        Err(_) => Err(ChainError::UnresolvableHop(hop.host.clone())),
    }
}

/// Applies the optional `user@` and `:port` written in the hop spelling.
fn apply_hop_overrides(hop: &JumpHop, mut host: ResolvedHost) -> ResolvedHost {
    if let Some(user) = &hop.user {
        host.user = user.clone();
    }
    if let Some(port) = hop.port {
        host.port = port;
    }
    host
}

/// The identity of a host for the cycle check: the **resolved** host, port
/// and user.
///
/// The **resolved** triple and not the spelling: two hops that name the same
/// machine in two ways (`bastion` and `192.0.2.10`) are the same machine, and
/// a chain that goes through both is a cycle however it is spelled.
fn identity(host: &ResolvedHost) -> String {
    format!("{}@{}:{}", host.user, host.hostname, host.port)
}

/// The chain as the status bar shows it: `k8s-1 → docker-1 → host`.
///
/// The **aliases**, because that is what the person wrote in the config and
/// what they recognise. A hop that names no alias shows its host name.
pub fn chain_text(chain: &[ResolvedHost]) -> String {
    chain
        .iter()
        .map(|host| host.alias.as_str())
        .collect::<Vec<_>>()
        .join(" → ")
}

/// The default port of a hop that names none.
pub fn default_port() -> u16 {
    defaults::DEFAULT_SSH_PORT
}
