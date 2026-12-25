//! `Match` with no arguments: a section that is applied unconditionally.
//!
//! `match_applies` relied on `conditions.iter().any(..)`, and a bare `Match` has
//! not a single condition, so the section was inactive without a message.
//!
//! That is the worst kind of bug in this file: a user who writes
//!
//! ```text
//! Match
//!     Compression yes
//! ```
//!
//! believes they have set compression, they have not, and nobody tells them they
//! are wrong. For `~/.ssh/config` a silently wrong value is worse than a loud
//! error.
//!
//! ## Which value wins
//!
//! "For each option the **first** obtained value wins", and that by iterating
//! over the blocks **in the order of reading the files**. Therefore a bare
//! `Match` — which per `ssh_config(5)` is the same thing as `Match all` — wins
//! **if it is higher in the file**, and not because it is "more specific". The
//! specificity of the pattern does not affect the resolution; what wins is what
//! is **processed first**.
//!
//! This is the same conclusion that the test
//! `match_before_a_host_block_obtains_its_value_first` already holds for
//! `Match all` — a bare `Match` must not be an exception, because per
//! `ssh_config(5)` it is its synonym.

use emuterra_sshconf::{
    resolve_with, Diagnostic, ForwardPolicy, IncludeLoader, MatchBlock, ParsedConfig, ResolveOpts,
};
use std::path::{Path, PathBuf};
use tempfile::TempDir;

/// A temp directory with `.ssh/config` — the same path the user has.
fn scratch() -> (TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let ssh = d.path().join(".ssh");
    std::fs::create_dir_all(&ssh).unwrap();
    (d, ssh)
}

/// Loads **only the main file**; `Include` stays an unresolved directive during
/// parsing, as in `include_resolve.rs`.
fn load(ssh: &Path) -> ParsedConfig {
    IncludeLoader::parse(&ssh.join("config")).0
}

fn opts(ssh: &Path) -> ResolveOpts {
    ResolveOpts::new(ssh)
}

fn conditions(b: &MatchBlock) -> Vec<&str> {
    b.conditions.iter().map(|c| c.kind.as_str()).collect()
}

/// Diagnostics about an unsupported `Match` criterion, in the order of
/// appearance.
///
/// FIX-4: `UnsupportedMatch` carries only the name of the criterion
/// (`condition`); the whole line and the place of the error are carried by
/// `file`/`line`, so this helper does **not** imitate them — that was exactly
/// the bug the CLI made with its own formatter.
fn reported_criteria(cfg: &ParsedConfig) -> Vec<&str> {
    cfg.diagnostics
        .iter()
        .filter_map(|d| match d {
            Diagnostic::UnsupportedMatch { condition, .. } => Some(condition.as_str()),
            _ => None,
        })
        .collect()
}

/// A bare `Match` is **obtained first**, so a later `Host` block loses — the same
/// rule as for `Match all` and for the same reason.
///
/// The section with zero conditions must be active: otherwise the value `2200`
/// would be **silently discarded**, `2222` from the `Host x` block would win and
/// the user would see the `Host` line as the source of the value.
#[test]
fn a_bare_match_before_a_host_block_wins_because_it_is_obtained_first() {
    let (_d, ssh) = scratch();
    std::fs::write(
        ssh.join("config"),
        "Match\n    Port 2200\n\nHost x\n    Port 2222\n",
    )
    .unwrap();

    let cfg = load(&ssh);
    let r = resolve_with(&cfg, "x", &opts(&ssh));

    assert_eq!(
        r.port, 2200,
        "the bare `Match` is obtained first in the order from the file, so it wins over \
         the later `Host` block — specificity does not affect the resolution"
    );
    assert_eq!(
        r.origins["port"].line, 2,
        "the origin is the line from the `Match` section, not from the `Host x` block"
    );
}

/// The reversed order: `Host` is obtained first, so `Host` wins.
///
/// **The control pair** for the previous test. An implementation that treated a
/// bare `Match` as an "override" (the last value wins, or "a bare `Match` always
/// wins") would fail here. Before the change the test did not fail — the previous
/// code ignored a bare `Match`, so `2222` won from the `Host x` block — so it is
/// a **pin** against a regression in the opposite direction, not a fix.
#[test]
fn a_bare_match_after_a_host_block_stays_unused() {
    let (_d, ssh) = scratch();
    std::fs::write(
        ssh.join("config"),
        "Host x\n    Port 2222\n\nMatch\n    Port 2200\n",
    )
    .unwrap();

    let cfg = load(&ssh);
    let r = resolve_with(&cfg, "x", &opts(&ssh));

    assert_eq!(
        r.port, 2222,
        "`Host x` is obtained first, so it wins by the same rule as in the previous test"
    );
}

/// A bare `Match` lasts until the next `Host` line — and that is the only limit
/// `ssh_config(5)` acknowledges.
///
/// The fixture deliberately puts a `StrictHostKeyChecking` line **between** the
/// `Match` line and the first `Host` line. Since `ssh_config(5)` has no
/// `MatchEnd` directive, the section ends at the first `Host`/`Match` **line**,
/// so a line written after `Match` but before `Host` still belongs to the
/// section. The `MatchEnd` item of the stream therefore arises **on** that line
/// (`parser.rs`), not before the directives in between.
///
/// Pin: if the section swallowed the `Host` blocks, `match_blocks()[0]` would
/// have the `Port` lines, `host_blocks()` would be empty, and `Origin.block` for
/// `Port` would never say `Host y`.
#[test]
fn a_bare_match_is_ended_by_the_next_host_line_and_the_directives_between_belong_to_the_section() {
    let (_d, ssh) = scratch();
    std::fs::write(
        ssh.join("config"),
        "Match\n    ForwardAgent yes\n\nStrictHostKeyChecking no\nHost x\n    Port 2222\n\n\
         Host y\n    Port 2200\n",
    )
    .unwrap();

    let cfg = load(&ssh);

    let sections = cfg.match_blocks();
    assert_eq!(sections.len(), 1, "one `Match` section");
    let in_section: Vec<&str> = sections[0]
        .directives
        .iter()
        .map(|d| d.key.as_str())
        .collect();
    assert_eq!(
        in_section,
        ["ForwardAgent", "StrictHostKeyChecking"],
        "`MatchEnd` arises on the `Host` line, so the line in between belongs to the section: {in_section:?}"
    );

    let blocks = cfg.host_blocks();
    let per_block: Vec<(String, Vec<String>)> = blocks
        .iter()
        .map(|b| {
            (
                b.patterns.join(" "),
                b.directives.iter().map(|d| d.key.clone()).collect(),
            )
        })
        .collect();
    assert_eq!(
        per_block,
        [
            ("x".to_string(), vec!["Port".to_string()]),
            ("y".to_string(), vec!["Port".to_string()])
        ],
        "both `Host` blocks get their own directives back, the section does not swallow them"
    );

    let r = resolve_with(&cfg, "y", &opts(&ssh));
    assert_eq!(r.port, 2200, "`Host y` gets its own value");
    assert_eq!(
        r.origins["port"].block, "y",
        "the origin says which **block** gave the value — here `Host y`, not the `Match` section"
    );
    assert_eq!(
        r.strict_host_key_checking,
        emuterra_sshconf::StrictMode::No,
        "a directive written before the `Host` line is in the section and is applied"
    );
    assert_eq!(
        r.origins["stricthostkeychecking"].line, 4,
        "the origin is the real line from the file (4, after the empty line), not the line number \
         within the `Match` block"
    );
    // This is NOT a consequence of the section widening: `ForwardAgent yes` was
    // obtained while the section was active and precisely therefore wins
    // everywhere in the file. A section that ends at a `Host` line does not take
    // an already obtained value back.
    assert!(
        r.forward_agent == ForwardPolicy::Yes,
        "a value obtained in the section stays in the accumulator for the whole pass"
    );
}

/// A file that is **only** a bare `Match` — all of its directives are applied.
///
/// This is the case from the task description: the user keeps settings at the
/// bottom of the file and does not know if they are silently ignored. If the
/// section were not active, the result would be the default values (`22`, `ask`,
/// `false`) instead of the written ones.
#[test]
fn a_file_of_only_a_bare_match_block_applies_all_directives() {
    let (_d, ssh) = scratch();
    std::fs::write(
        ssh.join("config"),
        "Match\n    Port 2200\n    User the_user\n    ForwardAgent yes\n    StrictHostKeyChecking no\n",
    )
    .unwrap();

    let cfg = load(&ssh);
    let r = resolve_with(&cfg, "any_alias", &opts(&ssh));

    assert_eq!(r.port, 2200, "`Port` from the bare `Match` block");
    assert_eq!(r.user, "the_user", "`User` from the bare `Match` block");
    assert!(
        r.forward_agent == ForwardPolicy::Yes,
        "`ForwardAgent` from the bare `Match` block"
    );
    assert_eq!(
        r.strict_host_key_checking,
        emuterra_sshconf::StrictMode::No,
        "`StrictHostKeyChecking` from the bare `Match` block"
    );
    assert!(
        cfg.host_blocks().is_empty(),
        "a `Match` section is not a `Host` block for any alias"
    );
}

/// A bare `Match` is **not** reported as unsupported and not as inert.
///
/// This is the limit of the rule the parser **no longer** contains ("the first
/// `Match` must be `all` or have no arguments"): a bare `Match` satisfies that
/// rule even without it — the section holds for every alias (`ssh_config(5)`: a
/// bare `Match` is `Match all`), so there is nothing to report.
#[test]
fn a_bare_match_is_not_reported_as_inert_unlike_a_conditional_match() {
    let (_d, ssh) = scratch();
    std::fs::write(ssh.join("config"), "Match\n    Port 2200\n").unwrap();
    let without_conditions = load(&ssh);

    assert!(
        !without_conditions
            .diagnostics
            .iter()
            .any(|d| matches!(d, Diagnostic::UnsupportedMatch { .. })),
        "a bare `Match` is `Match all` and there is nothing to report: {:?}",
        without_conditions.diagnostics
    );

    std::fs::write(ssh.join("config"), "Match host a\n    Port 2200\n").unwrap();
    let with_condition = load(&ssh);
    let reported = reported_criteria(&with_condition);
    assert_eq!(
        reported,
        Vec::<&str>::new(),
        "`Match host a` is a criterion we **evaluate**: the section holds for `a` and \
         does not hold for any other alias, so there is nothing to report and no reason why \
         it would be unapplied: {:?}",
        with_condition.diagnostics
    );
}

// ===========================================================================
// FIX-4: there is no rule "a conditional `Match` without a `Match all` above is inert"
// ===========================================================================
//
// This file claimed the opposite until FIX-4, and with an `ssh -G` check that
// contradicts it. The parser kept a `match_armed` state that became `true` only
// after `Match all` or a bare `Match`, and every conditional `Match` before that
// got the message "the section is inert". Nobody made anything up here — **the
// rule does not exist, neither in the specification nor in the client**:
//
// * `ssh_config(5)` (man 5 ssh_config on this machine) mentions `all` only as a
//   criterion that "must appear alone or immediately after canonical or final",
//   never as a condition that a block before it must exist;
// * `ssh -G` on this machine (OpenSSH_10.2p1) **applies** the section:
//
// ```text
// $ printf 'Match host web\n    Compression yes\n' > mA.conf
// $ ssh -G -F mA.conf web | grep -i '^compression'
// compression yes
// ```
//
// The consequence in this crate was ambiguous in two ways, and both showed up as
// a bug on a real machine: `validate` reported a condition that was applied
// ("condition ignored"), while `show` read the value out of the very same
// section. The user had to decide whom to believe; nobody gave them a reason.

/// A section without a `Match all` above **holds** and is **not** reported.
///
/// The `host web` condition is supported and, according to `ssh -G`, the section
/// is applied.
#[test]
fn a_conditional_match_above_match_all_is_not_inert() {
    let (_d, ssh) = scratch();
    std::fs::write(
        ssh.join("config"),
        "Match host web\n    Port 2200\n\nHost web\n    Port 2222\n",
    )
    .unwrap();

    let cfg = load(&ssh);
    assert!(
        !cfg.diagnostics
            .iter()
            .any(|d| matches!(d, Diagnostic::UnsupportedMatch { .. })),
        "a conditional `Match` without a `Match all` above it is applied (`ssh -G` on mA.conf \
         gives `compression yes`), so there is nothing to report: {:?}",
        cfg.diagnostics
    );

    let r = resolve_with(&cfg, "web", &opts(&ssh));
    assert_eq!(
        r.port, 2200,
        "the section is active: `host web` is a supported criterion and the alias is `web` \
         "
    );
}

/// **Reproduction of the controller**, verbatim: the same file on which `validate`
/// said "condition ignored", while `show` returned `compression` anyway.
///
/// The file is line by line the same as in the task; `ssh -G` on the same
/// machine gives `compression yes`, that is the section **holds**.
#[test]
fn a_match_host_after_the_hostname_line_is_not_reported_as_inert() {
    let (_d, ssh) = scratch();
    std::fs::write(
        ssh.join("config"),
        "Host web\n    HostName 10.0.0.1\n\nMatch host 10.0.0.1\n    Compression yes\n",
    )
    .unwrap();

    let cfg = load(&ssh);
    assert!(
        !cfg.diagnostics
            .iter()
            .any(|d| matches!(d, Diagnostic::UnsupportedMatch { .. })),
        "`Match host 10.0.0.1` is a supported criterion and `ssh -G` on the same file \
         says the section holds — the word `inert` in the report was arbitrary: {:?}",
        cfg.diagnostics
    );

    // The same section, the same file: `show` read the value out of it. If one
    // view of this file said the section was "ignored" and another said it was
    // "applied", the user had grounds for neither.
    let r = resolve_with(&cfg, "web", &opts(&ssh));
    assert_eq!(
        r.hostname, "10.0.0.1",
        "control step: the resolved name is the one through which `Match host` looks"
    );
    assert_eq!(
        r.origins.get("compression").map(|o| o.line),
        Some(5),
        "the value comes from the `Match` section (line 5), so the section is not ignored"
    );
}

/// The control pair: a section **below** a `Host` block, but with the same
/// criterion, is reported just like the one above — the order in the file does
/// not change whether the criterion exists.
#[test]
fn match_all_above_does_not_change_what_is_reported() {
    let (_d, ssh) = scratch();
    let file = ssh.join("config");

    std::fs::write(&file, "Match host web\n    Port 2200\n").unwrap();
    let without = load(&ssh).diagnostics.len();
    std::fs::write(
        &file,
        "Match all\n    Port 2200\n\nMatch host web\n    Port 2201\n",
    )
    .unwrap();
    let with = load(&ssh).diagnostics.len();

    assert_eq!(
        without, with,
        "adding a `Match all` above must not change the number of reports: the same sections, \
         the same criteria, the same diagnostics"
    );
}

/// `UnsupportedMatch` exists **only** for a criterion we do not evaluate.
///
/// This is the only definition of the variant after FIX-4, and therefore it is
/// written as a table: every row is a criterion from `ssh_config(5)`, `evaluated`
/// is "does `resolve::match_applies` understand this criterion", and `reported` is
/// what the user must see in `emt validate`. Changing one column without the
/// other fails this test.
#[test]
fn the_diagnostic_covers_exactly_the_difference_between_parsing_and_evaluating() {
    /// `(criterion, match_applies evaluates it, line in the file)`
    ///
    /// The list was read from `man 5 ssh_config` on this machine ("The available
    /// criteria keywords are: canonical, final, exec, localnetwork, host,
    /// originalhost, tagged, command, user, localuser, and version", plus
    /// `sessiontype`), not transcribed from the plan.
    ///
    /// The third element is the whole `Match` line, because three criteria take
    /// **no argument** (`ssh_config(5)`: "All criteria but all, canonical, and final
    /// require an argument") — `Match final value` is an error on this `ssh`
    /// ("missing argument for Match 'value'", exit 255), so such a line cannot
    /// serve as a fixture for any criterion.
    const TABLE: &[(&str, bool, &str)] = &[
        ("all", true, "Match all\n"),
        ("host", true, "Match host value\n"),
        ("originalhost", true, "Match originalhost value\n"),
        // `final` is kept during the walk as a flag (`is_final`), not as a
        // condition: in the only pass `resolve` knows it is always satisfied, so
        // it is "evaluated" — the section will not be reported because of it.
        ("final", true, "Match final\n"),
        ("canonical", false, "Match canonical\n"),
        ("exec", false, "Match exec value\n"),
        ("localnetwork", false, "Match localnetwork value\n"),
        ("user", false, "Match user value\n"),
        ("localuser", false, "Match localuser value\n"),
        ("tag", false, "Match tag value\n"),
        ("command", false, "Match command value\n"),
        ("sessiontype", false, "Match sessiontype value\n"),
        ("version", false, "Match version value\n"),
    ];

    let (_d, ssh) = scratch();
    for (criterion, evaluated, line) in TABLE {
        std::fs::write(ssh.join("config"), format!("{line}    Port 2200\n")).unwrap();
        let cfg = load(&ssh);
        let reported = reported_criteria(&cfg);

        assert_eq!(
            !reported.is_empty(),
            !*evaluated,
            "`{criterion}` ({line:?}): evaluated={evaluated}, reported={reported:?} — \
             the diagnostic must cover exactly the criteria `match_applies` does not understand"
        );
    }
}

/// An unevaluated criterion is reported **regardless** of whether it is above a
/// `Match all`.
///
/// This is the other side of the same change: the old `match_armed` reported an
/// unevaluated criterion **only** in the branch that did not run as long as the
/// block was not "armed". That is: a config with a single `Match user root` at the
/// top of the file reported nothing — the user got a silently unapplied section.
#[test]
fn an_unevaluated_criterion_is_reported_even_at_the_top_of_the_file() {
    let (_d, ssh) = scratch();
    std::fs::write(ssh.join("config"), "Match user root\n    Port 2200\n").unwrap();

    let cfg = load(&ssh);
    let reported = reported_criteria(&cfg);
    assert_eq!(
        reported,
        ["user"],
        "the message must name the **criterion** (`user`), not the whole line and not an invented \
         reason about `Match all`: {:?}",
        cfg.diagnostics
    );
}

/// `Match host=web` is a **legal** form and the section holds.
///
/// `ssh_config(5)`: "Each criterion has the form keyword=pattern (or keyword
/// pattern)". The parser treated the `=` character as the rest of the criterion
/// name, so the condition became the literal `host=web` — which we do not
/// evaluate, so the section was **silently inert**. Proof on a real machine:
///
/// ```text
/// $ printf 'Host web\n    HostName 10.0.0.1\n\nMatch host=10.0.0.1\n    Port 2200\n' > eq1.conf
/// $ ssh -G -F eq1.conf web | grep ^port
/// port 2200
/// ```
///
/// That is the same shape of bug as `Match host 10.0.0.1` before FIX-4 — only
/// without a message: the user writes a condition, the section is not applied and
/// nobody tells them.
#[test]
fn a_match_criterion_with_an_equals_sign_holds_just_like_one_with_a_space() {
    let (_d, ssh) = scratch();
    std::fs::write(
        ssh.join("config"),
        "Host web\n    HostName 10.0.0.1\n\nMatch host=10.0.0.1\n    Port 2200\n",
    )
    .unwrap();

    let cfg = load(&ssh);
    assert_eq!(
        reported_criteria(&cfg),
        Vec::<&str>::new(),
        "`host` is a criterion we evaluate; `=` is part of the pattern \
         (`ssh_config(5)`: \"the form keyword=pattern\"), not the name of the criterion: {:?}",
        cfg.diagnostics
    );

    let r = resolve_with(&cfg, "web", &opts(&ssh));
    assert_eq!(
        r.port, 2200,
        "`ssh -G` on the same file gives `port 2200`, so the section must hold"
    );
}

/// An unevaluated criterion is reported **once**, by the name of the criterion.
///
/// Without `tag` in the list of keys the parser split `Match tag foo` into two
/// conditions (`tag` with no value and `foo` as a "criterion"), so the diagnostic
/// would name `foo` as well — and `foo` is not a criterion, but the value the user
/// writes in the argument of `tag`.
#[test]
fn an_unknown_term_does_not_open_two_reported_criteria() {
    let (_d, ssh) = scratch();
    std::fs::write(ssh.join("config"), "Match tag foo\n    Port 2200\n").unwrap();

    let cfg = load(&ssh);
    let reported = reported_criteria(&cfg);
    assert_eq!(
        reported,
        ["tag"],
        "`tag` is a criterion from `ssh_config(5)` and its value `foo` is not a separate \
         criterion: {:?}",
        cfg.diagnostics
    );
}

/// A bare `Match` is kept as a section with **zero conditions**, not as a
/// synthetic `all`.
///
/// A pin of the representation: if the parser rewrote a bare `Match` into
/// `Match all`, `conditions` would have one pseudo-condition, `Origin.block` would
/// become `Match 1` in the `show` output instead of `Match`, and `match_blocks()`
/// would report a condition that is not written in the file. Activity is resolved
/// by `resolve` (`match_applies`), not by rewriting during the walk.
#[test]
fn a_bare_match_stays_a_section_with_zero_conditions_in_the_stream() {
    let (_d, ssh) = scratch();
    std::fs::write(ssh.join("config"), "Match\n    Port 2200\n").unwrap();
    let cfg = load(&ssh);

    let blocks = cfg.match_blocks();
    assert_eq!(blocks.len(), 1, "one `Match` section");
    assert!(
        conditions(&blocks[0]).is_empty(),
        "the conditions stay empty, got: {:?}",
        conditions(&blocks[0])
    );
    assert!(!blocks[0].is_final, "a bare `Match` is not `Match final`");
}

/// H1-3: `Origin.block` for a block with **zero** conditions must not carry a
/// number.
///
/// The condition count (`0` here) is not a line number, but it is displayed
/// exactly as if it were: `emt show` printed `Match 0`, which the user reads
/// as "block 0". Zero is nothing new — a bare `Match` is by definition without
/// arguments — so the number next to it has nothing to say and only misleads. The
/// block is therefore named without an index.
///
/// For a block with conditions `Match <n>` stays as it is: there `n` is the number
/// of real arguments from the file, not an artefact.
#[test]
fn a_bare_match_block_in_the_origin_has_no_invented_index() {
    let (_d, ssh) = scratch();
    std::fs::write(ssh.join("config"), "Match\n    Port 2200\n").unwrap();
    let cfg = load(&ssh);
    let r = resolve_with(&cfg, "anything", &opts(&ssh));

    assert_eq!(
        r.port, 2200,
        "first of all: the value comes from the bare `Match` block"
    );
    assert_eq!(
        r.origins["port"].block, "Match",
        "a bare `Match` has no arguments and therefore no index either; `Match 0` is read as a \
         block number, and that is not a number that exists in the file"
    );
}

/// The control pair for the previous test: a block with arguments **still**
/// carries the number.
///
/// If the fix swallowed the index everywhere, this test would fail. If the
/// previous test did not exist at all, this one would be the only one talking
/// about the display — so together they hold the boundary.
#[test]
fn a_conditional_match_block_in_the_origin_still_has_the_condition_count() {
    let (_d, ssh) = scratch();
    std::fs::write(
        ssh.join("config"),
        "Match all\n    Port 2200\n\nMatch host b\n    User from_section\n",
    )
    .unwrap();
    let cfg = load(&ssh);
    // The alias must pass the `host b` condition, otherwise the section is not
    // active and `User` never reaches `origins`.
    let r = resolve_with(&cfg, "b", &opts(&ssh));
    // `Match host b` has one condition (`host`) → `Match 1`, and that is a number
    // from the file.
    assert_eq!(
        r.origins["user"].block, "Match 1",
        "a conditional block keeps the number of arguments: zero was the special case"
    );
}

/// H1-2, deeper: `Match=` is a **bare** `Match`, not a conditional block with an
/// empty value.
///
/// The parser produced `value_parts = [""]` for `Match=` — a list with one empty
/// string, not an empty list — so `is_bare` was false and the section was reported
/// as inert. That way a user who writes `Match=` got a **silently unapplied
/// section**: the same kind of bug that is described at the top of this file as
/// the worst one, only for a different line.
///
/// The three forms of the same directive already give the same result for `Port`
/// (`parser::tests::three_forms_of_assignment_are_equivalent`); this test is the
/// same for `Match`.
#[test]
fn match_with_an_equals_sign_and_no_argument_is_a_bare_match() {
    let (_d, ssh) = scratch();
    std::fs::write(ssh.join("config"), "Match=\n    Port 2200\n").unwrap();
    let cfg = load(&ssh);

    assert!(
        !cfg.diagnostics
            .iter()
            .any(|d| matches!(d, Diagnostic::UnsupportedMatch { .. })),
        "`Match=` has nothing that could be inert — it is the same as `Match`: {:?}",
        cfg.diagnostics
    );
    let r = resolve_with(&cfg, "anything", &opts(&ssh));
    assert_eq!(
        r.port, 2200,
        "the section is applied; `Match=` with no arguments is `Match all` per `ssh_config(5)`"
    );
}

// ===========================================================================
// `Match … final`: `final` is a **criterion**, not a shortcut
// ===========================================================================
//
// `ssh_config(5)`: "The final keyword requests that the configuration be
// re-parsed (regardless of whether CanonicalizeHostname is enabled), and matches
// only during this final pass." That is: `final` is a condition that is evaluated
// in the pass that establishes the connection — the same pass that `resolve` does
// — and **ANDs with the other criteria**. It is not "apply regardless of the
// condition".
//
// Proof on a real machine, the same `ssh` (OpenSSH_10.2p1), the same second:
//
// ```text
// $ cat b.conf
// Match host other final
//     Port 2200
// Match host web
//     Port 2203
// $ ssh -G -F b.conf web | grep ^port
// port 2203            # the final block was NOT applied, and it did not stop processing either
// ```
//
// If `final` stopped processing the file at **its own occurrence**, the result
// would be `22`. If it applied the section unconditionally, it would be `2200`.
// The real `ssh` gives `2203`, that is `final` neither skips the condition nor
// stops later sections.
//
// Before the change: `is_final` stood **in front of** `match_applies` as a short
// circuit (`resolve.rs`: `… || *is_final || match_applies(..)`), so the section
// was active for every alias — the value from the `final` block leaked into all
// hosts without a single message. That was a silently wrong value: `Port 2203`
// for a host whose value is `Port 2200`.

/// `Match host other final` is **not** applied to `web`: the criterion decides.
#[test]
fn a_final_block_does_not_omit_the_criterion_for_other_aliases() {
    let (_d, ssh) = scratch();
    std::fs::write(
        ssh.join("config"),
        "Match host other final\n    Port 2203\n\nHost web\n    HostName 10.0.0.1\n    Port 2200\n",
    )
    .unwrap();

    let cfg = load(&ssh);
    let r = resolve_with(&cfg, "web", &opts(&ssh));

    assert_eq!(
        r.port, 2200,
        "`other` is not `web`, so the section does not hold; the value is from the `Host web` block"
    );
    assert_eq!(
        r.origins["port"].line, 6,
        "the origin is the `Port 2200` line in the `Host web` block, not the `final` section line"
    );
}

/// `final` does not stop later `Match` sections (proof `b.conf` above).
///
/// Unlike the previous test, here the final block brings no value that would win
/// — the control pair for an implementation that treated `final` as "stop
/// processing this file".
#[test]
fn a_final_block_does_not_stop_later_match_sections() {
    let (_d, ssh) = scratch();
    std::fs::write(
        ssh.join("config"),
        "Match host other final\n    Port 2200\nMatch host web\n    Port 2203\n",
    )
    .unwrap();

    let cfg = load(&ssh);
    let r = resolve_with(&cfg, "web", &opts(&ssh));

    assert_eq!(
        r.port, 2203,
        "`final` is a criterion, not the \"end of the file\": the later `Match host web` is still evaluated"
    );
}

/// A **pin** in the opposite direction: `final` must not become "unsupported" or
/// inert.
///
/// The same line as the first test, only with a condition that **passes**. An
/// implementation that removed `final` from activation together with the short
/// circuit (or that reported it as an unsupported condition) would fail here — and
/// that would be a bug in the opposite direction: `ssh_config(5)` allows `final`,
/// and the section is applied.
#[test]
fn a_final_block_is_applied_when_the_criterion_matches() {
    let (_d, ssh) = scratch();
    std::fs::write(ssh.join("config"), "Match host web final\n    Port 2203\n").unwrap();

    let cfg = load(&ssh);
    let r = resolve_with(&cfg, "web", &opts(&ssh));

    assert_eq!(
        r.port, 2203,
        "`web` is `web`: a section with `final` holds just like any other `Match` section"
    );
}

// ===========================================================================
// `Match host` looks at the **target hostname**, `originalhost` the alias
// ===========================================================================
//
// `ssh_config(5)`: "The criteria for the host keyword are matched against the
// target hostname, after any substitution by the Hostname or CanonicalizeHostname
// options. The originalhost keyword matches against the hostname as it was
// specified on the command-line."
//
// `CanonicalizeHostname` exists as a known directive
// (`parser::KNOWN_DIRECTIVES`) but is **not implemented** — there is no
// canonicalization of the name — so the "target hostname" for us is exactly what
// `HostName` gives, no more and no less.
//
// What the value of the "target hostname" is at the moment of evaluation, measured
// with the same `ssh -G`:
//
// ```text
// $ cat r.conf                  $ cat t.conf
// Host web                      Host web
//     HostName 10.0.0.1             HostName 10.0.0.1
// Match host 10.0.0.1           Match host web
//     Port 2200                      Port 2200
// $ ssh -G -F r.conf web → port 2200   $ ssh -G -F t.conf web → port 22
// ```
//
// That is: after the `HostName` line, `Match host` looks at the resolved name, and
// the alias no longer **passes**; before the `HostName` line it still looks at
// what is known at that moment (the expression with which the user invoked it).
// That is exactly what `TokenCtx::host` already carries — the "remote hostname
// **currently known**" — so all that is needed is for `match_applies` to get it
// too, instead of always looking at `alias`.

/// `Match host <resolved name>` holds after the `HostName` line.
#[test]
fn match_host_looks_at_the_resolved_hostname() {
    let (_d, ssh) = scratch();
    std::fs::write(
        ssh.join("config"),
        "Host web\n    HostName 10.0.0.1\nMatch host 10.0.0.1\n    Port 2200\n",
    )
    .unwrap();

    let cfg = load(&ssh);
    let r = resolve_with(&cfg, "web", &opts(&ssh));

    assert_eq!(
        r.port, 2200,
        "the target hostname is `10.0.0.1` (`ssh_config(5)`: \"after any substitution \
 by the Hostname option\"), so the section holds although it is called `web`"
    );
}

/// The control pair for the previous test: after the `HostName` line the alias no
/// longer passes.
///
/// The same file as `r.conf`, only with `Match host web`. The real `ssh -G` gives
/// `port 22`. This is the test that fails **before** the change (it gave `2200`)
/// and must fail after it — replacing "the alias" with "the resolved name" is not
/// a fix that only passes on one example.
#[test]
fn match_host_after_the_hostname_line_does_not_look_at_the_alias() {
    let (_d, ssh) = scratch();
    std::fs::write(
        ssh.join("config"),
        "Host web\n    HostName 10.0.0.1\nMatch host web\n    Port 2200\n",
    )
    .unwrap();

    let cfg = load(&ssh);
    let r = resolve_with(&cfg, "web", &opts(&ssh));

    assert_eq!(
        r.port, 22,
        "`web` is the alias, not the target hostname; after the `HostName` line the condition does not pass \
         (the same shape as `t.conf` above, `ssh -G` → `port 22`)"
    );
}

/// A **pin**: `originalhost` is the alias and stays the alias, even after the
/// `HostName` line.
///
/// The control pair that prevents a "fix" in which `originalhost` would start
/// looking at the resolved name: `ssh_config(5)` says it is matched against the
/// hostname "as it was specified on the command-line", and `ssh -G -F s.conf web`
/// gives `port 22`.
#[test]
fn match_originalhost_looks_at_the_alias_not_the_resolved_hostname() {
    let (_d, ssh) = scratch();
    std::fs::write(
        ssh.join("config"),
        "Host web\n    HostName 10.0.0.1\nMatch originalhost 10.0.0.1\n    Port 2200\n",
    )
    .unwrap();

    let cfg = load(&ssh);
    let r = resolve_with(&cfg, "web", &opts(&ssh));

    assert_eq!(
        r.port, 22,
        "`originalhost` is matched against the name from the command line (`web`), not against the `HostName` line"
    );
}

// ===========================================================================
// SEC-A-1: every criterion on one `Match` line has to hold
// ===========================================================================

/// `ssh_config(5)`: the criteria on a `Match` line are AND-ed. A section with
/// `host 10.0.0.2 originalhost web` must not apply to `web` (whose resolved
/// name is `10.0.0.1`) just because the `originalhost` half holds, and it must
/// apply when both halves hold.
#[test]
fn a_match_section_requires_every_criterion_to_hold() {
    let (_d, ssh) = scratch();
    std::fs::write(
        ssh.join("config"),
        "Host web\n    HostName 10.0.0.1\n\nMatch host 10.0.0.2 originalhost web\n    \
         Port 2200\n    StrictHostKeyChecking no\n",
    )
    .unwrap();

    let cfg = load(&ssh);
    let r = resolve_with(&cfg, "web", &opts(&ssh));
    assert_eq!(
        r.port, 22,
        "`host 10.0.0.2` is false; `originalhost web` alone must not activate the section"
    );
    assert_ne!(
        r.strict_host_key_checking,
        emuterra_sshconf::StrictMode::No,
        "a section whose `host` criterion is false must not weaken host-key checking"
    );

    std::fs::write(
        ssh.join("config"),
        "Host web\n    HostName 10.0.0.1\n\nMatch host 10.0.0.1 originalhost web\n    \
         Port 2200\n    StrictHostKeyChecking no\n",
    )
    .unwrap();
    let cfg = load(&ssh);
    let r = resolve_with(&cfg, "web", &opts(&ssh));
    assert_eq!(r.port, 2200, "both criteria hold, so the section applies");
    assert_eq!(
        r.strict_host_key_checking,
        emuterra_sshconf::StrictMode::No,
        "both criteria hold, so the section applies"
    );
}

/// `Match host … user …`: both criteria have to hold. `user` is a criterion
/// this build does not evaluate, so it cannot be proven to hold — and the
/// section with a matching `host` still does not apply.
#[test]
fn match_host_and_user_requires_both() {
    let (_d, ssh) = scratch();
    std::fs::write(
        ssh.join("config"),
        "Host web\n    HostName 10.0.0.1\n\nMatch host 10.0.0.1 user alice\n    Port 2200\n",
    )
    .unwrap();

    let cfg = load(&ssh);
    let r = resolve_with(&cfg, "web", &opts(&ssh));
    assert_eq!(
        r.port, 22,
        "`host` holds but `user` is not evaluated: the section must not apply"
    );
    assert_eq!(
        reported_criteria(&cfg),
        ["user"],
        "the unevaluated criterion is reported: {:?}",
        cfg.diagnostics
    );
}

/// A criterion this code does not evaluate makes the whole section not apply
/// (we cannot prove it holds), and the scanner sees the same answer.
#[test]
fn match_with_an_unevaluated_criterion_does_not_apply() {
    let (_d, ssh) = scratch();
    std::fs::write(
        ssh.join("config"),
        "Host web\n    HostName 10.0.0.1\n\nMatch host 10.0.0.1 exec true\n    \
         Port 2200\n    LocalCommand echo hi\n",
    )
    .unwrap();

    let cfg = load(&ssh);
    let r = resolve_with(&cfg, "web", &opts(&ssh));
    assert_eq!(
        r.port, 22,
        "`exec` cannot be proven to hold, so the section does not apply even though `host` does"
    );
    assert_eq!(
        reported_criteria(&cfg),
        ["exec"],
        "the unevaluated criterion keeps its diagnostic: {:?}",
        cfg.diagnostics
    );
    assert!(
        emuterra_sshconf::unsupported_for(&cfg, "web").is_empty(),
        "the section does not apply, so its directives are not this host's"
    );
}

/// `Match all` applies (and every criterion beside it still has to hold).
#[test]
fn match_all_applies() {
    let (_d, ssh) = scratch();
    std::fs::write(ssh.join("config"), "Match all\n    Port 2200\n").unwrap();

    let cfg = load(&ssh);
    let r = resolve_with(&cfg, "web", &opts(&ssh));
    assert_eq!(r.port, 2200, "`Match all` holds for every alias");
}

/// A `!` pattern in a `Match host` criterion excludes the name it matches,
/// whether it is written after a comma or as another token.
#[test]
fn match_host_negation_excludes_the_alias() {
    let (_d, ssh) = scratch();
    std::fs::write(
        ssh.join("config"),
        "Host web\n    HostName app.example.com\n\nMatch host *.example.com,!app.example.com\n    \
         Port 2200\n",
    )
    .unwrap();
    let cfg = load(&ssh);
    let r = resolve_with(&cfg, "web", &opts(&ssh));
    assert_eq!(r.port, 22, "the negated pattern excludes `app.example.com`");

    std::fs::write(
        ssh.join("config"),
        "Host web\n    HostName app.example.com\n\nMatch host *.example.com !blocked.example.com\n    \
         Port 2200\n",
    )
    .unwrap();
    let cfg = load(&ssh);
    let r = resolve_with(&cfg, "web", &opts(&ssh));
    assert_eq!(
        r.port, 2200,
        "the positive pattern matches and the negated one does not"
    );

    std::fs::write(
        ssh.join("config"),
        "Host web\n    HostName app.example.com\n\nMatch host *.example.com !app.example.com\n    \
         Port 2200\n",
    )
    .unwrap();
    let cfg = load(&ssh);
    let r = resolve_with(&cfg, "web", &opts(&ssh));
    assert_eq!(
        r.port, 22,
        "a whitespace-separated negated pattern excludes the alias too"
    );
}

/// The same negation rule for `Match originalhost`, which looks at the alias.
#[test]
fn match_originalhost_negation_excludes_the_alias() {
    let (_d, ssh) = scratch();
    std::fs::write(
        ssh.join("config"),
        "Match originalhost *,!web\n    Port 2200\n",
    )
    .unwrap();
    let cfg = load(&ssh);
    assert_eq!(
        resolve_with(&cfg, "web", &opts(&ssh)).port,
        22,
        "the negated pattern excludes the alias `web`"
    );
    assert_eq!(
        resolve_with(&cfg, "other", &opts(&ssh)).port,
        2200,
        "another alias matches the positive pattern and not the negation"
    );
}
