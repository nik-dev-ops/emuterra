//! Which real server the `#[ignore]`d tests may connect to.
//!
//! ## The rule, and why it is a refusal rather than a default
//!
//! Every other host in a developer's `~/.ssh/config` is somebody else's machine,
//! and a test that connects to one does so with credentials that came out of a
//! config file — so these tests **refuse** to name a different host rather than
//! falling back to one.
//!
//! A refusal, and not a default, because the alternative is a test that quietly
//! aims itself at whatever `EMUTERRA_TEST_HOST` happens to say in a shell that was
//! left over from another task.
//!
//! ## Why the address is resolved and not written here
//!
//! The three real-host test files used to carry a real address in their doc
//! comments as the example of how to run them, and
//! `crates/emuterra-secrets/tests/no_real_hosts.rs` fails the build when that
//! happens. Resolving it from the config is therefore not only tidier — it is the
//! only form of this test that can be committed.
//!
//! ## Overrides that are still accepted
//!
//! `EMUTERRA_TEST_PORT`, `EMUTERRA_TEST_USER` and `EMUTERRA_TEST_KEY` may be set,
//! because a developer's own machine is not obliged to keep the port, the user or
//! the key the config recorded. It survives as a variable only because it was in
//! every recipe that invokes these tests, and a recipe that names a variable the
//! code ignores is worse than one that names none.

use std::path::PathBuf;

/// The one alias these tests may connect to.
pub const ALLOWED_ALIAS: &str = "test-server";

/// Where to connect.
pub struct Target {
    pub host: String,
    pub port: u16,
    pub user: String,
    /// The identity file the config names, when it names one.
    pub key: Option<PathBuf>,
}

fn resolved(alias: &str) -> Result<emuterra_sshconf::ResolvedHost, String> {
    let home = emuterra_sshconf::home_dir().ok_or_else(|| {
        format!(
            "cannot find a home directory on this platform, so there is no `~/.ssh/config` to \
             resolve `{alias}` from"
        )
    })?;
    let dir = home.join(".ssh");
    let config = dir.join("config");
    if !config.exists() {
        return Err(format!(
            "there is no `{}` — these tests resolve their target from the developer's own \
             ssh config rather than carrying a host name in the repository",
            config.display()
        ));
    }
    let (parsed, opts) = (
        emuterra_sshconf::IncludeLoader::parse(&config).0,
        emuterra_sshconf::ResolveOpts::new(&dir),
    );
    let r = emuterra_sshconf::resolve_with(&parsed, alias, &opts);
    if r.hostname.is_empty() || r.hostname == alias {
        return Err(format!("`{}` has no host `{alias}`", config.display()));
    }
    Ok(r)
}

/// The alias the caller asked for, refusing anything but [`ALLOWED_ALIAS`].
fn alias() -> Result<String, String> {
    let alias = std::env::var("EMUTERRA_TEST_ALIAS").unwrap_or_else(|_| ALLOWED_ALIAS.to_string());
    check_alias(&alias)?;
    Ok(alias)
}

/// The rule itself, with the alias as an argument so that it can be **tested**
/// without the process-wide environment variable.
///
/// A version of this that quietly accepted any alias would pass every one of the
/// three test files, and none of them can prove it is refused: they ask for a
/// target and get one, or they panic on a refusal they never provoke.
fn check_alias(alias: &str) -> Result<(), String> {
    if alias == ALLOWED_ALIAS {
        return Ok(());
    }
    Err(format!(
        "refusing to connect to `{alias}`: the only real server this project may test against \
         is `{ALLOWED_ALIAS}`. Unset EMUTERRA_TEST_ALIAS, or point it at \
         `{ALLOWED_ALIAS}` and make sure `~/.ssh/config` has that host."
    ))
}

/// The environment variable by which the legacy fixture is named.
pub const FIXTURE_ENV: &str = "EMUTERRA_LEGACY_SSHD";

/// The legacy fixture: the OpenSSH 4.3p2 server that
/// `ci/legacy-sshd.sh` builds and runs on **this machine**.
///
/// The variable carries `host:port[:user]`. The host must be loopback and
/// the port must not be `22`: those two bounds are what keep this exception
/// from becoming the hole the [`ALLOWED_ALIAS`] rule exists to close — a
/// non-loopback value is refused the same way another alias is.
pub fn fixture_target() -> Result<Target, String> {
    let spec = std::env::var(FIXTURE_ENV).map_err(|_| {
        format!(
            "`{FIXTURE_ENV}` is not set — start the fixture with `ci/legacy-sshd.sh build` \
             and `ci/legacy-sshd.sh start`, then name it as `{FIXTURE_ENV}=host:port[:user]`"
        )
    })?;
    parse_fixture(&spec)
}

/// [`fixture_target`] without the process-wide environment variable, so that
/// the bounds are **tested** and not only described (same reason as
/// [`check_alias`]).
fn parse_fixture(spec: &str) -> Result<Target, String> {
    // `host:port` or `host:port:user`; an IPv6 host is bracketed (`[::1]`),
    // which is also how the address is written in every other URL. An
    // unbracketed host carries no colon of its own, so the pieces split from
    // the left.
    let (host, port_text, user) = if let Some(rest) = spec.strip_prefix('[') {
        let (host, tail) = rest
            .split_once(']')
            .ok_or_else(|| format!("`{spec}`: a bracketed host has no `]`"))?;
        let tail = tail
            .strip_prefix(':')
            .ok_or_else(|| format!("`{spec}`: expected `:port` after the bracketed host"))?;
        let mut parts = tail.splitn(2, ':');
        let port = parts
            .next()
            .ok_or_else(|| format!("`{spec}`: expected `host:port[:user]`"))?;
        (
            host.to_string(),
            port.to_string(),
            parts.next().unwrap_or("legacyuser"),
        )
    } else {
        let mut parts = spec.splitn(3, ':');
        let host = parts
            .next()
            .filter(|h| !h.is_empty())
            .ok_or_else(|| format!("`{spec}`: expected `host:port[:user]`"))?;
        let port = parts
            .next()
            .ok_or_else(|| format!("`{spec}`: expected `host:port[:user]`"))?;
        (
            host.to_string(),
            port.to_string(),
            parts.next().unwrap_or("legacyuser"),
        )
    };
    let port: u16 = port_text
        .parse()
        .map_err(|_| format!("`{spec}`: `{port_text}` is not a port number"))?;
    let loopback = host == "localhost"
        || host == "::1"
        || host
            .parse::<std::net::Ipv4Addr>()
            .is_ok_and(|a| a.is_loopback());
    if !loopback {
        return Err(format!(
            "refusing to connect to `{host}`: `{FIXTURE_ENV}` names the legacy fixture, which \
             `ci/legacy-sshd.sh` runs on the loopback of this machine. Any other server \
             is somebody's machine and is the alias rule's `{ALLOWED_ALIAS}` or nothing."
        ));
    }
    if port == 22 {
        return Err(format!(
            "refusing port 22: `{FIXTURE_ENV}` must point at the fixture's own high port, not \
             at a system sshd."
        ));
    }
    Ok(Target {
        host,
        port,
        user: user.to_string(),
        key: None,
    })
}

/// The target, or a message that says exactly what is wrong with the environment.
pub fn target() -> Result<Target, String> {
    let alias = alias()?;
    let r = resolved(&alias)?;

    let host = match std::env::var("EMUTERRA_TEST_HOST") {
        Ok(h) if h != r.hostname => {
            return Err(format!(
                "refusing to connect to `{h}`: this project tests against `{alias}`, which \
                 `~/.ssh/config` resolves to {}. Unset EMUTERRA_TEST_HOST.",
                r.hostname
            ));
        }
        _ => r.hostname.clone(),
    };

    let port = match std::env::var("EMUTERRA_TEST_PORT") {
        Ok(p) => p
            .parse::<u16>()
            .map_err(|_| format!("EMUTERRA_TEST_PORT={p:?} is not a port number"))?,
        Err(_) => r.port,
    };

    let user = std::env::var("EMUTERRA_TEST_USER").unwrap_or_else(|_| r.user.clone());

    let key = match std::env::var("EMUTERRA_TEST_KEY") {
        Ok(k) => Some(PathBuf::from(k)),
        Err(_) => r.identity_files.first().map(PathBuf::from),
    };

    Ok(Target {
        host,
        port,
        user,
        key,
    })
}

/// The target as a test expects it: a **panic** with the reason, never a default.
///
/// The tests below are `#[ignore]`d and were written before this rule existed, so
/// they ask for their environment with `expect`. A refusal has to be loud enough
/// that somebody who runs `--ignored` sees why nothing happened.
#[track_caller]
pub fn target_or_panic() -> Target {
    target().unwrap_or_else(|why| panic!("{why}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_allowed_alias_passes_and_every_other_one_is_refused() {
        assert!(
            check_alias(ALLOWED_ALIAS).is_ok(),
            "`{ALLOWED_ALIAS}` is the one alias these tests may use, and the rule refused it"
        );
        for other in ["anything-else", "GW5", "test-server ", "test-server5", ""] {
            let err =
                check_alias(other).expect_err("every alias but the allowed one must be refused");
            assert!(
                err.contains(ALLOWED_ALIAS),
                "a refusal must name the alias it would accept, got: {err}"
            );
        }
    }

    #[test]
    fn the_fixture_is_accepted_only_on_the_loopback_and_only_on_its_own_port() {
        let t = parse_fixture("localhost:2243").expect("the loopback fixture is accepted");
        assert_eq!(
            (t.host.as_str(), t.port, t.user.as_str()),
            ("localhost", 2243, "legacyuser")
        );
        let t = parse_fixture("127.0.0.1:2243:legacyuser").expect("the loopback address, named");
        assert_eq!(t.user, "legacyuser");
        let t = parse_fixture("[::1]:2243").expect("the IPv6 loopback in brackets");
        assert_eq!(t.host, "::1");

        let err = parse_fixture("test-server.example:2243")
            .err()
            .expect("a machine is not the fixture");
        assert!(
            err.contains(ALLOWED_ALIAS),
            "a refusal must name the rule: {err}"
        );
        assert!(
            err.contains("loopback"),
            "a refusal must say the bound: {err}"
        );
        let err = parse_fixture("172.16.99.99:2243")
            .err()
            .expect("a private address is not loopback either");
        assert!(
            err.contains("loopback"),
            "a refusal must say the bound: {err}"
        );
        let err = parse_fixture("localhost:22")
            .err()
            .expect("port 22 is the system sshd, not the fixture");
        assert!(
            err.contains("high port"),
            "a refusal must say the bound: {err}"
        );
        assert!(
            parse_fixture("localhost").err().is_some(),
            "a host without a port is not a target"
        );
        assert!(
            parse_fixture("localhost:notaport").err().is_some(),
            "a port has to be a number"
        );
    }
}
