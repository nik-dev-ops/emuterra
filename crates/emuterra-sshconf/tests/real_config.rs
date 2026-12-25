//! Test on the real user `~/.ssh/config`.
//!
//! Ignored by default (CI must not break for somebody who has no such config):
//! ```text
//! cargo test -p emuterra-sshconf --test real_config -- --ignored --nocapture
//! ```
//!
//! This is the only test that touches user data, and it only **reads**.
//!
//! **What changed in relation to the previous version of the file.**
//! `IncludeLoader::load` (which resolved all included files at load time) no
//! longer exists: `IncludeLoader::parse` reads only the main file, and the
//! included files are resolved by `scan_all`/`resolve` at resolve time. Therefore
//! this file can no longer ask `load` "how many files were read" — it asks the
//! `ScanReport`. The claims are **the same**, obtained from a different source.
//!
//! **Why the file no longer reads `HOME` itself.** `HOME` **does not exist on
//! Windows** (there it is `USERPROFILE`), and the old `env::var_os("HOME")?`,
//! because of the `?` on a missing variable, returned an **error** and not a
//! skip: the test could not even start on a Windows machine, and the message
//! would not say why. Now the file asks the same
//! [`emuterra_sshconf::home_dir`] that the production code asks, and when there
//! is no user config it **skips with a reason**, never silently.

//! **Why the file names no host.** It used to resolve three aliases out of the
//! developer's own config by name. That put three real host names into the
//! repository, and the only way to stop that was to remove the names — which left
//! the tests able to check nothing at all. So every test here is now either
//! **property-based** (it walks the config that is really there and asserts that
//! *something* on it holds) or **named by an environment variable** the developer
//! sets for their own machine (`EMUTERRA_TEST_ALIAS`, `EMUTERRA_LEGACY_ALIAS`,
//! `EMUTERRA_HINTS_ALIAS`), with a printed skip when it is not set. The claims did
//! not change; the two that needed a *specific* host now say which host they need
//! and wait to be told.
//!
//! `crates/emuterra-secrets/tests/no_real_hosts.rs` is the other half: it fails
//! the build when a host name from this config reaches a tracked file.

use emuterra_sshconf::{
    resolve_with, AuthPolicy, HostBlock, IncludeLoader, ResolveOpts, ScanReport, StrictMode,
};

fn ssh_dir() -> Option<std::path::PathBuf> {
    // The shared function, not `HOME` by hand: `HOME` does not exist on Windows,
    // so `var_os("HOME")?` here would give an error instead of a skip.
    let home = emuterra_sshconf::home_dir()?;
    let dir = home.join(".ssh");
    (dir.join("config").exists()).then_some(dir)
}

/// Skip with a reason. A skip without a reason is a class this project already
/// keeps in mind (`plan_ili_preskoci` in `plan_consistency.rs`), so the reason is
/// printed.
fn skip(reason: &str) {
    eprintln!("skipped: {reason}");
}

fn config_missing() -> bool {
    match ssh_dir() {
        Some(_) => false,
        None => {
            skip(concat!(
                "there is no user `~/.ssh/config` (or the home is not determined on this platform) — ",
                "on Windows that is `%USERPROFILE%\\.ssh\\config`"
            ));
            true
        }
    }
}

fn load() -> Option<(emuterra_sshconf::ParsedConfig, ResolveOpts)> {
    let dir = ssh_dir()?;
    let opts = ResolveOpts::new(&dir);
    Some((IncludeLoader::parse(&dir.join("config")).0, opts))
}

fn scan() -> Option<ScanReport> {
    let (cfg, opts) = load()?;
    Some(cfg.scan_all(&opts))
}

fn resolve(alias: &str) -> Option<emuterra_sshconf::ResolvedHost> {
    let (cfg, opts) = load()?;
    Some(resolve_with(&cfg, alias, &opts))
}

fn by_name(blocks: &[HostBlock], alias: &str) -> bool {
    blocks.iter().any(|h| h.patterns.iter().any(|p| p == alias))
}

/// The alias the developer's own test host goes by, or a skip.
///
/// The environment variable exists so that **no real host name is written into
/// this file**. The default is the one server this project may test against,
/// which `no_real_hosts.rs` allowlists for that reason and no other.
fn test_alias() -> Option<String> {
    let alias = std::env::var("EMUTERRA_TEST_ALIAS").unwrap_or_else(|_| "test-server".to_string());
    if by_name(&scan()?.hosts, &alias) {
        Some(alias)
    } else {
        skip(&format!(
            "`~/.ssh/config` has no host `{alias}` — set EMUTERRA_TEST_ALIAS to an alias of \
             yours to run this one"
        ));
        None
    }
}

#[test]
#[ignore = "requires the real ~/.ssh/config"]
fn parses_real_config_without_panicking() {
    if config_missing() {
        return;
    }
    let report = scan().expect("`~/.ssh/config` was checked above");
    assert!(!report.files.is_empty(), "no file was read");
    assert!(
        !report.hosts.is_empty(),
        "the config must have at least one Host block"
    );

    for block in &report.hosts {
        let alias = &block.patterns[0];
        let r = resolve(alias).expect("the same reason as above");
        assert!(!r.hostname.is_empty(), "empty hostname for {alias}");
        assert!(r.port > 0, "zero port for {alias}");
    }
}

#[test]
#[ignore = "requires the real ~/.ssh/config"]
fn loads_include_glob_from_dot_ssh_config() {
    if config_missing() {
        return;
    }
    let report = scan().expect("`~/.ssh/config` was checked above");
    assert!(
        report.files.len() >= 2,
        "Include ~/.ssh/config.d/* should load several files, loaded: {}",
        report.files.len()
    );
    assert!(
        report.hosts.len() >= 50,
        "the user config has 60+ hosts, found: {}",
        report.hosts.len()
    );
}

#[test]
#[ignore = "requires the real ~/.ssh/config"]
fn wildcard_host_provides_global_defaults() {
    if config_missing() {
        return;
    }
    // A `Host *` block sits at the end of an OpenSSH config and carries the
    // defaults. The test no longer names which host it resolves: it takes the
    // **first concrete alias in the file**, which is whatever the developer's
    // config happens to open with, and the claim — that the wildcard block's
    // value arrives at it — is a claim about the resolver, not about a host.
    let report = scan().expect("`~/.ssh/config` was checked above");
    let Some(alias) = report
        .hosts
        .iter()
        .flat_map(|b| b.patterns.iter())
        .find(|p| emuterra_sshconf::is_concrete_alias(p))
        .cloned()
    else {
        skip("the config has no concrete `Host` alias to resolve");
        return;
    };
    let r = resolve(&alias).expect("`~/.ssh/config` was checked above");
    assert_eq!(
        r.strict_host_key_checking,
        StrictMode::No,
        "a `Host *` that says `StrictHostKeyChecking no` must reach the alias `{alias}`"
    );
}

#[test]
#[ignore = "requires the real ~/.ssh/config"]
fn a_password_only_legacy_host_keeps_its_algorithms() {
    if config_missing() {
        return;
    }
    // This one **cannot** be made property-based: the claim is about a host with
    // `PubkeyAuthentication no` and the SHA-1 algorithm list, and no config is
    // obliged to have one. So the developer names it, and the test says which
    // host it wanted when the config does not have it.
    let alias =
        std::env::var("EMUTERRA_LEGACY_ALIAS").unwrap_or_else(|_| "test-server".to_string());
    let report = scan().expect("`~/.ssh/config` was checked above");
    if !by_name(&report.hosts, &alias) {
        skip(&format!(
            "no host `{alias}` in this config — set EMUTERRA_LEGACY_ALIAS to an alias of a \
             legacy (OpenSSH 4.3) host of yours to run this one"
        ));
        return;
    }
    let r = resolve(&alias).expect("the same reason as above");
    assert_eq!(r.auth, AuthPolicy::PasswordOnly);
    assert!(
        !r.pubkey_auth,
        "the host named by EMUTERRA_LEGACY_ALIAS has PubkeyAuthentication no"
    );
    assert!(
        r.ciphers.iter().any(|c| c == "3des-cbc"),
        "+3des-cbc must survive the resolve, got: {:?}",
        r.ciphers
    );
    assert!(r.macs.iter().any(|m| m == "hmac-sha1"));
    assert!(
        r.kex.iter().any(|k| k == "diffie-hellman-group14-sha1"),
        "got: {:?}",
        r.kex
    );
}

#[test]
#[ignore = "requires the real ~/.ssh/config"]
fn non_standard_ports_are_preserved() {
    if config_missing() {
        return;
    }
    // Every host in the config that declares a `Port`, resolved and compared.
    // This is the property the old version asserted about three **named** aliases,
    // and it is a stronger form of the same claim: the old loop was wrapped in
    // `if by_name { … }`, so a config missing one of the three passed without
    // checking it.
    let report = scan().expect("`~/.ssh/config` was checked above");
    let mut checked = 0usize;
    for block in &report.hosts {
        let Some(alias) = block
            .patterns
            .iter()
            .find(|p| emuterra_sshconf::is_concrete_alias(p))
        else {
            continue;
        };
        let declared: Vec<u16> = block
            .directives
            .iter()
            .filter(|d| d.key.eq_ignore_ascii_case("port"))
            .filter_map(|d| d.value.trim().parse().ok())
            .collect();
        for want in declared {
            let r = resolve(alias).expect("the same reason as above");
            assert_eq!(r.port, want, "the port for `{alias}` must stay {want}");
            checked += 1;
        }
    }
    if checked == 0 {
        skip("the config has no host with an explicit `Port`, so there is nothing to preserve");
    }
}

#[test]
#[ignore = "requires the real ~/.ssh/config"]
fn identity_files_point_to_real_keys() {
    if config_missing() {
        return;
    }
    let Some(alias) = test_alias() else {
        return;
    };
    let r = resolve(&alias).expect("`~/.ssh/config` was checked above");
    assert!(
        !r.identity_files.is_empty(),
        "the alias `{alias}` has no IdentityFile; this project tests against a host with a key"
    );
    for f in &r.identity_files {
        assert!(
            std::path::Path::new(f).exists(),
            "the IdentityFile `{f}` that `{alias}` names does not exist — `emt ssh {alias}` \
             would fail on the key, which is what this test exists to catch"
        );
    }
    assert!(
        r.identities_only,
        "`{alias}` sets IdentitiesOnly, so only that key may be offered"
    );
}

#[test]
#[ignore = "requires the real ~/.ssh/config"]
fn hash_hints_from_comments_are_captured() {
    if config_missing() {
        return;
    }
    // The claim is that an **indented** `#username`/`#password` comment becomes a
    // host hint and a column-0 comment does not. Which host has them is the
    // developer's business, so they say so; the assertions are unchanged.
    let alias = std::env::var("EMUTERRA_HINTS_ALIAS").unwrap_or_else(|_| "test-server".to_string());
    let report = scan().expect("`~/.ssh/config` was checked above");
    if !by_name(&report.hosts, &alias) {
        skip(&format!(
            "no host `{alias}` in this config — set EMUTERRA_HINTS_ALIAS to an alias of a host \
             whose block has indented `#username`/`#password` comments to run this one"
        ));
        return;
    }
    let b = report
        .hosts
        .iter()
        .find(|h| h.patterns.iter().any(|p| p == &alias))
        .expect("the same reason as above");

    // the included file has indented `#username root` and `#password _`
    assert_eq!(b.hints.username.as_deref(), Some("root"));
    assert_eq!(b.hints.password.as_deref(), Some("_"));
    // `# PROD` / `# ====` in column 0 belong to the file, not to the host
    assert!(
        b.hints.notes.is_empty(),
        "comments in column 0 must not become host hints: {:?}",
        b.hints.notes
    );
}

#[test]
#[ignore = "requires the real ~/.ssh/config"]
fn resolve_is_idempotent_and_deterministic() {
    if config_missing() {
        return;
    }
    // **Every** concrete alias in the config, not four named ones: the claim is
    // that `resolve` is a function, and checking four of them checked four
    // samples of it.
    let report = scan().expect("`~/.ssh/config` was checked above");
    let aliases: Vec<String> = report
        .hosts
        .iter()
        .flat_map(|b| b.patterns.iter())
        .filter(|p| emuterra_sshconf::is_concrete_alias(p))
        .cloned()
        .collect();
    assert!(
        !aliases.is_empty(),
        "the config must have at least one concrete alias"
    );
    for alias in &aliases {
        let a = resolve(alias).expect("the same reason as above");
        let b = resolve(alias).expect("the same reason as above");
        assert_eq!(a, b, "resolve must be deterministic for {alias}");
    }
}
