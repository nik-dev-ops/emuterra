//! `Include` at `resolve()` time: order, token context, the guards and the
//! scanning.
//!
//! Two claims this file holds:
//!
//! 1. an `Include` inside a `Match` block is resolved;
//! 2. `%h` is per `ssh_config(5)` the **remote** hostname, so it is expanded
//!    only once the alias is known.
//!
//! Every test in this file must be able to fail; the tests that only pin already
//! correct behaviour carry a comment that says so.

use emuterra_sshconf::include::TokenCtx;
use emuterra_sshconf::{
    expand_tokens, resolve_with, Diagnostic, ForwardPolicy, IncludeLoader, ParsedConfig,
    ResolveOpts,
};
use std::path::{Path, PathBuf};
use tempfile::TempDir;

fn write(dir: &Path, rel: &str, content: &str) -> PathBuf {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().expect("every fixture has a parent")).unwrap();
    std::fs::write(&p, content).unwrap();
    p
}

/// A temp directory with `.ssh/config` — the same path the user has.
fn scratch() -> (TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let ssh = d.path().join(".ssh");
    std::fs::create_dir_all(&ssh).unwrap();
    (d, ssh)
}

/// Loads **only the main file**: `Include` stays an unresolved directive during
/// parsing, and `resolve`/`scan_all` resolves it with the alias context.
fn load(ssh: &Path) -> ParsedConfig {
    IncludeLoader::parse(&ssh.join("config")).0
}

/// `ssh_dir` must be the directory **from which the config was loaded**, not
/// `$HOME/.ssh` — otherwise a relative `Include` in the test would look for the
/// wrong file.
fn opts(ssh: &Path) -> ResolveOpts {
    ResolveOpts::new(ssh)
}

fn patterns(blocks: &[emuterra_sshconf::HostBlock]) -> Vec<String> {
    blocks
        .iter()
        .map(|b| b.patterns.join(" "))
        .collect::<Vec<_>>()
}

// ---------------------------------------------------------------------------
// 1. `Include` inside a `Match` block
// ---------------------------------------------------------------------------

/// An `Include` inside a `Match` section must be resolved.
///
/// `parsed.includes` holds only the directives **before** the first block, so the
/// loader must also look at the directives of `Host` and `Match` blocks; an
/// `Include` in a `Match` block must not be silently discarded.
#[test]
fn include_inside_a_match_block_is_resolved() {
    let (_d, ssh) = scratch();
    let inc = write(&ssh, "extra.conf", "ForwardAgent yes\n");
    write(
        &ssh,
        "config",
        "Match all\n    Include extra.conf\n\nHost x\n    User ux\n",
    );

    let cfg = load(&ssh);
    let r = resolve_with(&cfg, "x", &opts(&ssh));

    assert!(
        r.forward_agent == ForwardPolicy::Yes,
        "a directive from a file included in a `Match` block must be applied"
    );
    assert_eq!(
        r.origins.get("forwardagent").map(|o| &o.file),
        Some(&inc),
        "the origin must be the included file, not the main config"
    );
}

// ---------------------------------------------------------------------------
// 2 + 3. the `Match` / `Host` order — a pair
// ---------------------------------------------------------------------------

/// The first-obtained-value follows the **order from the file**, not "all `Host`
/// then all `Match`".
///
/// Fixture.
///
/// Why exactly so: "First obtained" means first *processed in that order*, not
/// "the most specific". "the specificity of the pattern **does not** affect the
/// resolution". Therefore the block that is higher in the file wins, regardless of
/// whether it is `Host` or `Match`.
///
/// **Why the name was changed.** The old name claimed literally the **opposite**
/// of the specification ("a `Match` in front of a `Host` block does not win").
/// The new name describes what the test really claims: the value is obtained
/// first, so it wins.
///
/// Applying all `Host` blocks before all `Match` blocks would give `2222` from
/// the `Host x` block.
#[test]
fn match_before_a_host_block_obtains_its_value_first() {
    let (_d, ssh) = scratch();
    write(
        &ssh,
        "config",
        "Match all\n    Port 2200\n\nHost x\n    Port 2222\n",
    );

    let cfg = load(&ssh);
    let r = resolve_with(&cfg, "x", &opts(&ssh));

    assert_eq!(
        r.port, 2200,
        "`Match all` is first in the file, so its value wins; the previous \
         code applied all `Host` blocks before all `Match` blocks"
    );
    assert_eq!(r.origins["port"].line, 2, "the origin is the `Match` block");
}

/// The reversed order of the same file: the `Host` block is first, so `Host`
/// wins.
///
/// This is the **control** pair for the previous test: an implementation that
/// had "fixed" the order so that `Match` always wins would fail here. Before this
/// task the test did not fail — the previous code gave `2222` here too — so it is
/// a **pin**, not a fix: it prevents a regression in the opposite direction.
#[test]
fn host_after_a_match_block_wins() {
    let (_d, ssh) = scratch();
    write(
        &ssh,
        "config",
        "Host x\n    Port 2222\n\nMatch all\n    Port 2200\n",
    );

    let cfg = load(&ssh);
    let r = resolve_with(&cfg, "x", &opts(&ssh));

    assert_eq!(
        r.port, 2222,
        "the `Host` block is first in the file, so it wins by the same rule as the previous test"
    );
}

// ---------------------------------------------------------------------------
// 4 + 5. included blocks stand **in place of** the directive
// ---------------------------------------------------------------------------

/// Included blocks enter the stream **at the place of the `Include` directive**,
/// not at the end.
///
/// Appending the included blocks **after** reading all included files would give
/// the order `c, a, b` instead of `a, c, b`.
#[test]
fn an_included_block_lands_where_the_include_directive_is() {
    let (_d, ssh) = scratch();
    write(&ssh, "inc.conf", "Host c\n    User uc\n");
    write(
        &ssh,
        "config",
        "Host a\n    User ua\n\nInclude inc.conf\n\nHost b\n    User ub\n",
    );

    let cfg = load(&ssh);
    let report = cfg.scan_all(&opts(&ssh));

    assert_eq!(
        patterns(&report.hosts),
        ["a", "c", "b"],
        "the included block stands between `Host a` and `Host b`, not in front of both"
    );
}

/// Directives from an included file that have **no** `Host` line join the block
/// from which the file was included — that is the textual substitution from
/// `ssh_config(5)`.
///
/// Discarding a directive outside a block (in the header of the included file)
/// would let the included file contribute only its own `Host` blocks.
#[test]
fn top_directives_from_the_file_join_the_block_it_was_included_from() {
    let (_d, ssh) = scratch();
    let inc = write(&ssh, "inc.conf", "ForwardAgent yes\nCompression yes\n");
    write(
        &ssh,
        "config",
        "Host a\n    User ua\n    Include inc.conf\n    Port 2201\n",
    );

    let cfg = load(&ssh);
    let r = resolve_with(&cfg, "a", &opts(&ssh));

    assert!(
        r.forward_agent == ForwardPolicy::Yes,
        "a directive with no `Host` line in the included file belongs to the surrounding block"
    );
    assert_eq!(r.origins["forwardagent"].file, inc);
    assert_eq!(
        r.port, 2201,
        "the block after `Include` still belongs to the same `Host` block"
    );
    assert_eq!(r.user, "ua", "`User` from the main file wins");
}

// ---------------------------------------------------------------------------
// 6 + 7. the guards: depth and cycle
// ---------------------------------------------------------------------------

/// Depth ≤ 5 works, depth 6 gives **`IncludeDepth`**, not `IncludeCycle`.
///
/// Reporting `IncludeCycle` for depth would be **false** (a cycle is a different
/// thing) and would lose the information the user needs: "you went past the depth limit", not
/// "you ran into yourself".
#[test]
fn include_exceeds_the_depth_limit() {
    let (_d, ssh) = scratch();
    write(&ssh, "config", "Include n1.conf\n");
    for i in 1..=6 {
        let next = if i < 6 {
            format!("Include n{}.conf\n", i + 1)
        } else {
            String::new()
        };
        // `Include` in the **header** of the file (before the `Host` line),
        // otherwise it would belong to the block `h{i}` and be skipped for every
        // other alias.
        write(
            &ssh,
            &format!("n{i}.conf"),
            &format!("{next}Host h{i}\n    Port 22{i:02}\n"),
        );
    }

    let cfg = load(&ssh);
    let report = cfg.scan_all(&opts(&ssh));

    let depth: Vec<_> = report
        .diagnostics
        .iter()
        .filter_map(|d| match d {
            Diagnostic::IncludeDepth { path, limit } => Some((path.clone(), *limit)),
            _ => None,
        })
        .collect();
    assert_eq!(
        depth.len(),
        1,
        "exactly one exceeded depth: {:?}",
        report.diagnostics
    );
    assert!(
        depth[0].0.ends_with("n6.conf"),
        "depth 6 is the first one past the limit, got: {}",
        depth[0].0.display()
    );
    assert_eq!(depth[0].1, 5, "the depth limit is 5");
    assert!(
        !report
            .diagnostics
            .iter()
            .any(|d| matches!(d, Diagnostic::IncludeCycle { .. })),
        "exceeding the depth is NOT a cycle: {:?}",
        report.diagnostics
    );
    assert_eq!(
        report.files.len(),
        6,
        "config + n1..n5: depth 6 was not even read"
    );
    assert_eq!(
        resolve_with(&cfg, "h5", &opts(&ssh)).port,
        2205,
        "the last allowed depth is read and applied"
    );
}

/// A cycle A→B→A: both files are read **once**, the cycle is reported, and the
/// remaining blocks are still applied.
///
/// The `Include` that closes the cycle deliberately stands in a `Match` block: the
/// previous `IncludeLoader` looked only at the file header and at `Host` blocks,
/// so that line was silently discarded and the cycle was not reported at all.
///
/// `seen` is keyed by **realpath within a single pass**, not globally: two
/// different aliases must see the same included files.
#[test]
fn an_include_cycle_is_excluded_and_the_rest_is_still_read() {
    let (_d, ssh) = scratch();
    write(&ssh, "a.conf", "Include b.conf\n\nHost a\n    User ua\n");
    write(
        &ssh,
        "b.conf",
        "Match all\n    Include config\n\nHost b\n    User ub\n",
    );
    let cfg_path = write(&ssh, "config", "Include a.conf\n\nHost x\n    User ux\n");

    let cfg = load(&ssh);
    let report = cfg.scan_all(&opts(&ssh));

    let cycles: Vec<_> = report
        .diagnostics
        .iter()
        .filter_map(|d| match d {
            Diagnostic::IncludeCycle { path } => Some(path.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        cycles,
        [cfg_path],
        "the only cycle is the return to `config`, and it is from a `Match` block"
    );
    assert_eq!(
        report.files.len(),
        3,
        "each file is read at most once in a pass: {:?}",
        report
            .files
            .iter()
            .map(|p| p
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned())
            .collect::<Vec<_>>()
    );
    assert_eq!(
        patterns(&report.hosts),
        ["b", "a", "x"],
        "`b` is at the place of the `Include b.conf` line in `a.conf`, which is above `Host a`"
    );

    // Two different aliases see the same included files — `seen` is **not**
    // global.
    assert_eq!(resolve_with(&cfg, "a", &opts(&ssh)).user, "ua");
    assert_eq!(resolve_with(&cfg, "x", &opts(&ssh)).user, "ux");
    assert_eq!(
        resolve_with(&cfg, "b", &opts(&ssh)).user,
        "ub",
        "the block from `b.conf` is applied even when the alias does not go through `a.conf`"
    );
}

// ---------------------------------------------------------------------------
// 8 + 9. `%h` is the remote hostname and fills in while walking
// ---------------------------------------------------------------------------

/// `%h` is the remote hostname — currently known, not the local one.
///
/// `Host foo` + `HostName bar` + `Include %h.conf` must read `bar.conf`.
///
/// Expanding the tokens in `load_file`, before the alias is known, would make
/// `Include %h.conf` look for a file by the name of the **local machine**.
///
/// The test can fail in another way too: changing the `HostName` line to another
/// name must change which file is read.
#[test]
fn token_h_is_the_remote_hostname_from_the_previous_hostname_line() {
    let (_d, ssh) = scratch();
    write(&ssh, "bar.conf", "ForwardAgent yes\n");
    write(&ssh, "foo.conf", "ForwardAgent no\n");
    write(
        &ssh,
        "config",
        "Host foo\n    HostName bar\n    Include %h.conf\n",
    );

    let cfg = load(&ssh);
    let r = resolve_with(&cfg, "foo", &opts(&ssh));

    assert!(
        r.forward_agent == ForwardPolicy::Yes,
        "it must read `bar.conf` (the value from the `HostName` line), not `foo.conf`"
    );
    let sources: Vec<String> = cfg
        .scan_all(&opts(&ssh))
        .files
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert!(
        sources.contains(&"bar.conf".to_string()) && !sources.contains(&"foo.conf".to_string()),
        "`HostName` decides which file is read, got: {sources:?}"
    );
}

/// Without a `HostName` line `%h` falls back to the **alias** — that is OpenSSH
/// behaviour.
///
/// The same directive in the same file resolves **differently** depending on
/// whether `HostName` has been read: that is the difference "one context for the
/// whole file" cannot express.
#[test]
fn token_h_falls_back_to_the_alias_when_there_is_no_hostname() {
    let (_d, ssh) = scratch();
    write(&ssh, "foo.conf", "ForwardAgent yes\n");
    write(&ssh, "config", "Host foo\n    Include %h.conf\n");

    let cfg = load(&ssh);
    let r = resolve_with(&cfg, "foo", &opts(&ssh));

    assert!(
        r.forward_agent == ForwardPolicy::Yes,
        "without a `HostName` line `%h` is the alias (`foo`), so `foo.conf` is read"
    );
}

// ---------------------------------------------------------------------------
// 16. every top-level `Include` is read
// ---------------------------------------------------------------------------

/// Every **top-level** `Include` of the parent file is read.
///
/// The walk restores the parent's block state after it descends into an
/// included file, so the second `Include` of the parent file is a top-level
/// directive again — and a top-level `Include` is always read.
///
/// **What it was:** the included file's **last** `Host` block stayed in force
/// in the parent file. `section` is never set back to `None` (`ssh_config(5)`
/// has no "end of a block"), so `active()` became `block_active` alone — and
/// `block_active` is false for every alias that does not match that block.
/// The parent's **next** `Include` was therefore read as if it were inside that
/// block, and was **skipped**.
///
/// **What it cost:** on a fixture (2000 hosts over eight included files)
/// the resolver found **250** of the 2000 hosts — the ones in the **first**
/// included file — while `emt validate` (the same walk with another
/// purpose) read **all nine** files. `emt show <host>` answered the
/// **defaults** for every host that lives in the second or a later file.
///
/// The rule that is **not** broken: an `Include` inside a `Host` block that
/// does **not** match the alias is still skipped — that is OpenSSH's own rule,
/// and `an_include_in_a_block_that_does_not_match_is_skipped` (below) pins it.
#[test]
fn every_top_level_include_is_read() {
    let (_d, ssh) = scratch();
    write(&ssh, "a", "Host aa\n    HostName 192.0.2.2\n");
    write(&ssh, "b", "Host bb\n    HostName 192.0.2.3\n");
    write(&ssh, "config", "Include a\nInclude b\n");

    let cfg = load(&ssh);
    let o = opts(&ssh);

    let aa = resolve_with(&cfg, "aa", &o);
    assert_eq!(aa.hostname, "192.0.2.2", "the first included file is read");

    let bb = resolve_with(&cfg, "bb", &o);
    assert_eq!(
        bb.hostname, "192.0.2.3",
        "the second included file is read too — the walk restores the parent's block state"
    );
}

/// The **diagnostics** of every included file are seen.
///
/// The same leak, seen from the other side: a `MissingInclude` in the **second**
/// included file was never reported, because the file was never read. The
/// diagnostic carries a file and a line and nothing about the block, so it was
/// the *reading* that was missing, not the reporting.
///
/// The alias is **`zz`**, which matches no block at all: with the alias `aa` the
/// first included file's block would match it, the leaked state would say
/// "active", and the second `Include` would be read even with the leak — so the
/// test would pass for the wrong reason.
#[test]
fn the_diagnostics_of_every_included_file_are_reported() {
    let (_d, ssh) = scratch();
    write(&ssh, "a", "Host aa\n    HostName 192.0.2.2\n");
    write(&ssh, "b", "Include missing.conf\n");
    write(&ssh, "config", "Include a\nInclude b\n");

    let cfg = load(&ssh);
    let o = opts(&ssh);

    let binding = resolve_with(&cfg, "zz", &o);
    let missing: Vec<&String> = binding
        .diagnostics
        .iter()
        .filter_map(|d| match d {
            Diagnostic::MissingInclude { pattern, .. } => Some(pattern),
            _ => None,
        })
        .collect();
    assert_eq!(
        missing,
        ["missing.conf"],
        "the fault in the second included file is reported"
    );

    // The same file, seen by the other purpose: the two passes must agree.
    let report = cfg.scan_all(&o);
    let scanned: Vec<&String> = report
        .diagnostics
        .iter()
        .filter_map(|d| match d {
            Diagnostic::MissingInclude { pattern, .. } => Some(pattern),
            _ => None,
        })
        .collect();
    assert_eq!(
        scanned,
        ["missing.conf"],
        "`validate` and `resolve` see the same files"
    );
}

/// An `Include` inside a `Host` block that does **not** match the alias is
/// **skipped**.
///
/// This is OpenSSH's own rule, and the fix for the leak above does **not**
/// touch it: the check is made with the **including** file's block state, and
/// the included file's own state is a state of its own.
///
/// The control for `every_top_level_include_is_read`: a fix that made every
/// `Include` be read would break this one.
#[test]
fn an_include_in_a_block_that_does_not_match_is_skipped() {
    let (_d, ssh) = scratch();
    // A **global** directive — one with no `Host` line — so that it would
    // apply to every alias if the file were read at all.
    write(&ssh, "other", "ForwardAgent yes\n");
    write(&ssh, "config", "Host aa\n    User uaa\n    Include other\n");

    let cfg = load(&ssh);
    let o = opts(&ssh);

    // `aa` matches the block, so the file **is** read.
    let aa = resolve_with(&cfg, "aa", &o);
    assert_eq!(
        aa.user, "uaa",
        "the alias that matches the block is resolved"
    );
    assert!(
        aa.forward_agent == ForwardPolicy::Yes,
        "the included file is read for the alias that matches the block"
    );

    // `bb` does not match the block, so the file is **not** read for it.
    let bb = resolve_with(&cfg, "bb", &o);
    assert!(
        bb.forward_agent == ForwardPolicy::No,
        "the alias that does not match the block does not get the included file"
    );
    assert_eq!(
        bb.user,
        emuterra_sshconf::defaults::default_user(),
        "and it keeps the default user"
    );
}

/// Every host of **every** included file is resolved.
///
/// The shape of that fixture (2000 hosts over eight included files) in a
/// size a test can afford: eight files, twenty-five hosts each. Before the
/// fix, the resolver found the hosts of the **first** file only — 250 of 2000
/// in the measured fixture — because every `Include` after the first was
/// skipped.
///
/// The number of hosts is deliberately small: the walk is **O(hosts) per
/// alias**, so a test with 2000 hosts would spend its time in the walk and
/// not in the rule.
#[test]
fn every_host_of_every_included_file_is_resolved() {
    const FILES: usize = 8;
    const HOSTS: usize = 25;

    let (_d, ssh) = scratch();
    let mut config = String::new();
    for f in 0..FILES {
        let name = format!("part{f}");
        config.push_str(&format!("Include {name}\n"));
        let mut body = String::new();
        for h in 0..HOSTS {
            body.push_str(&format!(
                "Host host{f:02}-{h:02}\n    HostName 192.0.2.{}\n",
                f * HOSTS + h + 1
            ));
        }
        write(&ssh, &name, &body);
    }
    write(&ssh, "config", &config);

    let cfg = load(&ssh);
    let o = opts(&ssh);

    let mut resolved = 0;
    for f in 0..FILES {
        for h in 0..HOSTS {
            let alias = format!("host{f:02}-{h:02}");
            let r = resolve_with(&cfg, &alias, &o);
            assert_eq!(
                r.hostname,
                format!("192.0.2.{}", f * HOSTS + h + 1),
                "the host of the {f}. included file is resolved"
            );
            resolved += 1;
        }
    }
    assert_eq!(
        resolved,
        FILES * HOSTS,
        "every host of every file is resolved"
    );

    let report = cfg.scan_all(&o);
    assert_eq!(
        report.files.len(),
        FILES + 1,
        "the scan reads the main file and the {FILES} included ones"
    );
}

// ---------------------------------------------------------------------------
// 10 + 11 + 14. the token table
// ---------------------------------------------------------------------------

/// `%d` is the **local home directory**, not `~/.ssh`.
#[test]
fn token_d_is_the_local_home_and_not_the_ssh_dir() {
    let ctx = ctx_fixture();
    assert_eq!(
        expand_tokens("%d/x", &ctx),
        "/home/tester/x",
        "`%d` is `$HOME`"
    );
    assert!(
        !expand_tokens("%d", &ctx).ends_with("/.ssh"),
        "`%d` is not `~/.ssh`; got: {}",
        expand_tokens("%d", &ctx)
    );
}

/// `%r` is the **remote** user, `%i` is the **local** real uid.
///
/// The two used to be mixed up: The pin was made before the change to the plan.
#[test]
fn token_r_is_the_remote_user_and_token_i_is_the_local_uid() {
    let ctx = ctx_fixture();
    assert_eq!(
        expand_tokens("%r/%i", &ctx),
        "root/4242",
        "`%r` is the remote user, `%i` is the local real uid"
    );
    assert_ne!(
        expand_tokens("%r", &ctx),
        expand_tokens("%i", &ctx),
        "`%r` must not lead to the real uid"
    );
    assert_eq!(expand_tokens("%n@%p:%L", &ctx), "alias@2222:box");
    assert_eq!(expand_tokens("%l", &ctx), "box.example.com");
}

/// An unknown token stays **literal**, and not an empty string.
///
/// Pin: the existing behaviour (`%x` → `%x`) which must not be changed in passing.
#[test]
fn an_unknown_token_stays_literal() {
    let ctx = ctx_fixture();
    assert_eq!(expand_tokens("%x/%z", &ctx), "%x/%z");
    assert_eq!(expand_tokens("100%%", &ctx), "100%");
    assert_eq!(expand_tokens("trailing %", &ctx), "trailing %");
    assert_eq!(expand_tokens("plain", &ctx), "plain");
}

fn ctx_fixture() -> TokenCtx {
    TokenCtx {
        home: PathBuf::from("/home/tester"),
        local_user: "tester".into(),
        local_host: "box.example.com".into(),
        local_host_short: "box".into(),
        uid: 4242,
        alias: "alias".into(),
        host: "remote".into(),
        user: Some("root".into()),
        port: Some(2222),
        depth: 0,
    }
}

// ---------------------------------------------------------------------------
// 12 + 13. several patterns and the first-obtained value from the file
// ---------------------------------------------------------------------------

/// `Include a.conf b.conf` resolves **both**, in that order.
///
/// Pin: the previous code already resolved both, in the order in the directive.
/// What is **pinned** here is the order of *application*: `Ciphers` carries an
/// algorithm list where the last one wins (`acc.algos` replaces, because `+`/`-`
/// must see all previous ones), so the value `3des-cbc` proves that `b.conf` is
/// applied **after** `a.conf`.
#[test]
fn tokens_for_several_patterns_separated_by_whitespace() {
    let (_d, ssh) = scratch();
    write(&ssh, "a.conf", "Ciphers +3des-cbc\n");
    write(&ssh, "b.conf", "Ciphers 3des-cbc\n");
    write(&ssh, "config", "Host m\n    Include a.conf b.conf\n");

    let cfg = load(&ssh);
    let report = cfg.scan_all(&opts(&ssh));

    let names: Vec<String> = report
        .files
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        names,
        ["config", "a.conf", "b.conf"],
        "the reading order follows the order in the directive"
    );
    assert_eq!(
        resolve_with(&cfg, "m", &opts(&ssh)).ciphers,
        ["3des-cbc"],
        "`b.conf` is applied after `a.conf` — were it the other way round, `+3des-cbc` would \
         be last and the list would stay at the default"
    );
}

/// The first-obtained value follows the **order from the file**, across `Match`,
/// `Host` and the included file.
///
/// The fixture has four values of the same key in three files: `Match all` at the
/// top, two `Host` blocks in the main file and one included file. `2200` wins,
/// from the `Match all` section — because it is first in the file.
///
/// Applying all `Host` blocks before all `Match` blocks would let the value
/// `2201` from the `Host x` block win.
#[test]
fn the_first_obtained_value_follows_the_order_from_the_file() {
    let (_d, ssh) = scratch();
    write(&ssh, "one.conf", "Port 2202\n");
    write(
        &ssh,
        "config",
        "Match all\n    Port 2200\n\nHost x\n    Port 2201\n\nInclude one.conf\n\nHost y\n    Port 2203\n",
    );

    let cfg = load(&ssh);
    assert_eq!(
        resolve_with(&cfg, "x", &opts(&ssh)).port,
        2200,
        "the first value in the file wins"
    );
    assert_eq!(
        resolve_with(&cfg, "y", &opts(&ssh)).port,
        2200,
        "the same order holds for every alias"
    );
}

// ---------------------------------------------------------------------------
// 15. `scan_all` sees all the files
// ---------------------------------------------------------------------------

/// `scan_all` reports a `MissingInclude` from a file that **no alias
/// activates**.
///
/// `validate` must see all diagnostics, while `resolve(alias)` sees only what
/// that alias activates. If `scan_all` descended into the `Include` of only the
/// active branches, this test would fail — and that is exactly the pattern of bug
/// that is being fixed (Include is now resolved in `resolve`).
#[test]
fn scan_all_sees_the_diagnostics_of_all_files() {
    let (_d, ssh) = scratch();
    write(
        &ssh,
        "extra.conf",
        "Host hidden\n    Include missing.conf\n",
    );
    write(
        &ssh,
        "config",
        "Include extra.conf\n\nHost other\n    User uo\n",
    );

    let cfg = load(&ssh);
    let report = cfg.scan_all(&opts(&ssh));

    let missing: Vec<&String> = report
        .diagnostics
        .iter()
        .filter_map(|d| match d {
            Diagnostic::MissingInclude { pattern, .. } => Some(pattern),
            _ => None,
        })
        .collect();
    assert_eq!(
        missing,
        ["missing.conf"],
        "`validate` must see a file that no watched alias activates"
    );
    assert_eq!(report.files.len(), 2, "config + extra.conf");

    // Contrast: `resolve` for an alias that does **not** go through that
    // `Include` must not see the diagnostic — otherwise the scan would be correct
    // only because `resolve` had already made it, and not because everything was
    // walked.
    let r = resolve_with(&cfg, "other", &opts(&ssh));
    assert!(
        !r.diagnostics
            .iter()
            .any(|d| matches!(d, Diagnostic::MissingInclude { .. })),
        "resolve for `other` does not activate `hidden`, so it does not see that Include: {:?}",
        r.diagnostics
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// Three defects that `real_config.rs` cannot see, found by reading it.
//
// `tests/real_config.rs` passes 8/8 against this machine's real
// `~/.ssh/config` — and it would still pass with all three of these in place,
// because the real file has no BOM, no lone-CR line ending, and no `%h` in
// `HostName`. That is why they are pinned here, on inputs anyone can produce.
// ─────────────────────────────────────────────────────────────────────────────

/// A UTF-8 BOM is what most Windows editors write, and it is not text: it makes
/// the first key `\u{feff}Host`, which parses as an unknown directive. The whole
/// file then looks empty and every session silently disappears.
#[test]
fn a_utf8_bom_before_the_first_key_is_not_a_directive() {
    let (_d, ssh) = scratch();
    write(&ssh, "config", "Host web\n  HostName web.example\n");
    write(&ssh, "bom", "\u{feff}Host web\n  HostName web.example\n");

    let plain = load(&ssh);
    assert!(plain.diagnostics.is_empty(), "{:?}", plain.diagnostics);

    let bom = IncludeLoader::parse(&ssh.join("bom")).0;
    let r = resolve_with(&bom, "web", &opts(&ssh));
    assert_eq!(r.hostname, "web.example", "a BOM is not part of the key");
    assert!(
        r.diagnostics.is_empty(),
        "a BOM is not text: {:?}",
        r.diagnostics
    );
}

/// Classic-Mac line endings: one `\r`, no `\n` anywhere. Splitting on `\n` alone
/// turns the entire file into one line and one malformed directive.
#[test]
fn a_carriage_return_alone_separates_lines() {
    let (_d, ssh) = scratch();
    write(&ssh, "config", "Host web\r  HostName web.example\r");

    let cfg = load(&ssh);
    assert!(cfg.diagnostics.is_empty(), "{:?}", cfg.diagnostics);
    let r = resolve_with(&cfg, "web", &opts(&ssh));
    assert_eq!(r.hostname, "web.example");
}

/// `%h` is "the **remote** hostname, **as currently known**", and while a
/// `HostName` line is being applied that is the alias being connected to. Today
/// the output model returns the literal `%h`, so the connect attempt goes to a
/// string called `%h`.
#[test]
fn host_name_percent_h_expands_in_the_output_model() {
    let (_d, ssh) = scratch();
    write(
        &ssh,
        "config",
        "Host jump\n  HostName jump.example\nHost web\n  HostName %h\n",
    );
    let r = resolve_with(&load(&ssh), "web", &opts(&ssh));
    // "as currently known" = the alias, NOT the inactive block's HostName.
    assert_eq!(r.hostname, "web", "today: the literal \"%h\"");
}

/// `HostName` accepts `%%` and `%h` — **and nothing else**.
#[test]
fn host_name_expands_percent_percent_and_nothing_else() {
    let (_d, ssh) = scratch();
    write(&ssh, "config", "Host web\n  HostName %h.example\n");
    let r = resolve_with(&load(&ssh), "web", &opts(&ssh));
    assert_eq!(r.hostname, "web.example");

    // An earlier version of this test asserted that `%r` stayed literal, which is
    // the rule for the other column.
    let (_d2, ssh2) = scratch();
    write(&ssh2, "config", "Host web\n  HostName %r\n");
    let r2 = resolve_with(&load(&ssh2), "web", &opts(&ssh2));
    assert_eq!(
        r2.hostname, "",
        "a named token with no value expands to nothing"
    );

    let (_d3, ssh3) = scratch();
    write(&ssh3, "config", "Host web\n  HostName %C\n");
    let r3 = resolve_with(&load(&ssh3), "web", &opts(&ssh3));
    assert_eq!(
        r3.hostname, "%C",
        "a token the table does not name stays literal"
    );
}

/// `User` and `Port` are **not** directives that accept tokens. the design says
/// the expansion that happens there "is a deviation from OpenSSH and must be
/// recorded as a deviation" — so the honest thing is that it does not happen in
/// the output model, and an unsupported token is reported rather than swallowed.
#[test]
fn user_and_port_do_not_expand_tokens_they_do_not_accept() {
    let (_d, ssh) = scratch();
    write(&ssh, "config", "Host web\n  User %u\n");
    let r = resolve_with(&load(&ssh), "web", &opts(&ssh));
    assert_eq!(
        r.user, "%u",
        "a silent expansion here is an unrecorded deviation"
    );

    // `Port %p` is the one that connects to the **wrong service**: it does not
    // parse, so it falls back to the default port. It must at least say so —
    // a silent 22 is a working connection to something else.
    let (_d2, ssh2) = scratch();
    write(&ssh2, "config", "Host web\n  Port %p\n");
    let r2 = resolve_with(&load(&ssh2), "web", &opts(&ssh2));
    assert_eq!(r2.port, 22);
    let reports_it = r2.diagnostics.iter().any(|d| {
        matches!(
            d,
            Diagnostic::BadValue { directive, .. } if directive.eq_ignore_ascii_case("Port")
        )
    });
    assert!(
        reports_it,
        "a Port that does not parse must be reported, not silently defaulted: {:?}",
        r2.diagnostics
    );
}
