//! The directives this build does **not** honour, and the way to find them.
//!
//! ## What is claimed here
//!
//! 1. **The table holds the rejected directives**, each with its phase.
//! 2. **A directive is found only when it belongs to this host.** A
//!    `LocalForward` in another host's block is not this host's directive, and
//!    a refusal that named it would send the reader to the wrong file.
//! 3. **The place is the line** — the `file:line` the directive was written
//!    on, which is the only thing a person can go and look at.
//! 4. **The pure function and the resolution agree.** They are two drivers of
//!    **one** rule (the scanner), and a config that is parsed whole is the
//!    case where they can be compared.
//! 5. **The pure function reads no file.** An `Include` is not followed by it —
//!    the resolution's walk is the one that descends into the included files,
//!    and it finds their directives too.
//!
//! No host is named but an example: `web-1`, `db-1` and `192.0.2.10`.

use std::path::Path;

use emuterra_sshconf::{
    resolve_with, unsupported_for, unsupported_in_command_line, IncludeLoader, ResolveOpts,
    UNSUPPORTED_DIRECTIVES,
};
use tempfile::TempDir;

/// A config parsed from a string — the file it pretends to be in is named, so
/// the `file:line` a refusal carries is a real path.
fn cfg(text: &str) -> emuterra_sshconf::ParsedConfig {
    emuterra_sshconf::parse(text, Path::new("/tmp/example/config"))
}

/// The `file:line` of a found directive.
fn place(directive: &emuterra_sshconf::UnsupportedDirective) -> String {
    directive.location.text()
}

/// The table holds the directives this build still rejects, in order.
///
/// The three **forward** directives are **not** in it any more: they are
/// honoured, and the resolution reads them (`crate::forwards`).
#[test]
fn the_table_keeps_only_the_remaining_unsupported_directives() {
    let keys: Vec<&str> = UNSUPPORTED_DIRECTIVES.iter().map(|spec| spec.key).collect();
    assert_eq!(
        keys,
        vec!["LocalCommand", "PermitLocalCommand", "ProxyCommand",],
        "the table is this list, in this order"
    );
}

/// The phase each directive names: the rest is v2.
#[test]
fn the_table_names_the_phase_that_builds_each_directive() {
    for spec in UNSUPPORTED_DIRECTIVES {
        assert_eq!(
            spec.phase, "v2",
            "the `{}` directive names the wrong phase",
            spec.key
        );
    }
}

/// A directive of the host's **own** block is found, with the place it was
/// written on.
#[test]
fn a_directive_of_the_hosts_own_block_is_found_with_its_place() {
    let config =
        cfg("Host web-1\n    HostName 192.0.2.10\n    ProxyCommand ssh -W %h:%p bastion\n");
    let found = unsupported_for(&config, "web-1");

    assert_eq!(found.len(), 1, "the one directive of the block: {found:?}");
    assert_eq!(found[0].key, "ProxyCommand");
    assert_eq!(
        place(&found[0]),
        "/tmp/example/config:3",
        "the place is the file and the line the directive was written on"
    );
    assert!(
        found[0].sentence().contains("ProxyCommand"),
        "the sentence names the directive: {}",
        found[0].sentence()
    );
    assert!(
        found[0].sentence().contains("/tmp/example/config:3"),
        "the sentence names the place: {}",
        found[0].sentence()
    );
    assert!(
        found[0].sentence().contains("not supported"),
        "the sentence says it is not supported: {}",
        found[0].sentence()
    );
}

/// A directive of **another** host is not this host's directive.
#[test]
fn a_directive_of_another_host_is_not_the_refusal() {
    let config = cfg(
        "Host web-1\n    HostName 192.0.2.10\n\nHost db-1\n    HostName 192.0.2.11\n    \
         ProxyCommand ssh -W %h:%p bastion\n",
    );

    assert!(
        unsupported_for(&config, "web-1").is_empty(),
        "the `ProxyCommand` belongs to `db-1`, and a refusal that named it would \
         send the reader to a line that has nothing to do with `web-1`"
    );
    let found = unsupported_for(&config, "db-1");
    assert_eq!(found.len(), 1, "it is `db-1`'s directive: {found:?}");
    assert_eq!(found[0].key, "ProxyCommand");
}

/// A directive in the **header** of the file belongs to every host, because
/// OpenSSH applies it to all of them.
#[test]
fn control_master_in_the_header_is_applied_to_every_host() {
    let config = cfg("ControlMaster auto\n\nHost web-1\n    HostName 192.0.2.10\n");
    let found = unsupported_for(&config, "web-1");

    assert!(
        found.is_empty(),
        "the supported directive is not refused: {found:?}"
    );
    assert!(resolve_with(&config, "web-1", &ResolveOpts::default()).control_master);
}

/// A directive in a `Match` section is found when the section **holds** for the
/// alias, and not when it does not.
#[test]
fn supported_control_master_in_a_match_section_is_not_refused() {
    let config = cfg(
        "Match host web-1\n    ControlMaster auto\n\nMatch host db-1\n    \
         LocalCommand echo hi\n",
    );

    let web = unsupported_for(&config, "web-1");
    assert!(
        web.is_empty(),
        "the supported directive is not refused: {web:?}"
    );
    assert!(resolve_with(&config, "web-1", &ResolveOpts::default()).control_master);

    let db = unsupported_for(&config, "db-1");
    assert_eq!(
        db.len(),
        1,
        "the other section holds for `db-1`, and it says something else: {db:?}"
    );
    assert_eq!(
        db[0].key, "LocalCommand",
        "each alias gets the directive of **its own** section"
    );
}

/// The **pure** function and the **resolution** agree — they are two drivers
/// of one rule, and a config that is parsed whole is the case where they can
/// be compared.
#[test]
fn the_pure_function_and_the_resolution_agree() {
    let config = cfg(
        "Host web-1\n    HostName 192.0.2.10\n    ProxyCommand ssh -W %h:%p bastion\n\n\
         Host db-1\n    HostName 192.0.2.11\n    ControlPath /tmp/db-1.sock\n",
    );

    for alias in ["web-1", "db-1", "app-2"] {
        let pure = unsupported_for(&config, alias);
        let resolved = resolve_with(&config, alias, &ResolveOpts::default());
        assert_eq!(
            pure, resolved.unsupported,
            "the two drivers of the rule must answer the same for `{alias}`"
        );
    }
}

/// The pure function reads **no file**: an `Include` is not followed by it.
///
/// The **resolution's** walk is the one that descends into the included files
/// — and it finds their directives too (the next test). A function that read
/// a file would be a function whose answer depends on the state of the
/// machine, and the table's whole point is that it is a rule.
#[test]
fn the_pure_function_reads_no_file() {
    let dir = TempDir::new().expect("a temporary directory");
    let included = dir.path().join("extra.conf");
    std::fs::write(
        &included,
        "Host web-1\n    ProxyCommand ssh -W %h:%p bastion\n",
    )
    .expect("the included file");
    let main = dir.path().join("config");
    std::fs::write(
        &main,
        format!(
            "Include {}\n",
            included.to_string_lossy().replace('\\', "/")
        ),
    )
    .expect("the main file");

    let (parsed, _) = IncludeLoader::parse(&main);
    assert!(
        unsupported_for(&parsed, "web-1").is_empty(),
        "the pure function walks the config as it was parsed and reads no file, \
         so the directive of the **included** file is not in its answer"
    );
}

/// The **resolution** finds the directive of an **included** file — which is
/// the case that matters, because a config that `Include`s its hosts is the
/// ordinary shape of a config.
#[test]
fn the_resolution_finds_a_directive_in_an_included_file() {
    let dir = TempDir::new().expect("a temporary directory");
    let included = dir.path().join("extra.conf");
    std::fs::write(
        &included,
        "Host web-1\n    HostName 192.0.2.10\n    ProxyCommand ssh -W %h:%p bastion\n",
    )
    .expect("the included file");
    let main = dir.path().join("config");
    std::fs::write(
        &main,
        format!(
            "Include {}\n",
            included.to_string_lossy().replace('\\', "/")
        ),
    )
    .expect("the main file");

    let (parsed, _) = IncludeLoader::parse(&main);
    let resolved = resolve_with(&parsed, "web-1", &ResolveOpts::new(dir.path()));

    assert_eq!(
        resolved.unsupported.len(),
        1,
        "the directive of the included file is found: {:?}",
        resolved.unsupported
    );
    assert_eq!(resolved.unsupported[0].key, "ProxyCommand");
}

/// The **command line** is refused the same way as the file, and it is
/// reported from the command line's own name — a command line has no lines.
#[test]
fn the_command_line_is_refused_the_same_way() {
    let found = unsupported_in_command_line(&[
        ("Port".to_string(), "2222".to_string()),
        ("LocalCommand".to_string(), "echo hi".to_string()),
    ]);

    assert_eq!(found.len(), 1, "only the one directive: {found:?}");
    assert_eq!(found[0].key, "LocalCommand");
    assert_eq!(
        found[0].location.text(),
        "<command line>",
        "the command line has no file and no line"
    );
    assert!(
        found[0].sentence().contains("command line"),
        "the sentence says where it was written: {}",
        found[0].sentence()
    );
}

// ---------------------------------------------------------------------------
// The authentication methods this build does not have
// ---------------------------------------------------------------------------

/// The methods a `PreferredAuthentications` value names, as the diagnostics
/// name them.
fn the_unsupported_methods(diagnostics: &[emuterra_sshconf::Diagnostic]) -> Vec<String> {
    diagnostics
        .iter()
        .filter_map(|d| match d {
            emuterra_sshconf::Diagnostic::UnsupportedAuthMethod { method, .. } => {
                Some(method.clone())
            }
            _ => None,
        })
        .collect()
}

/// A method this build does not implement is **named**, and the rest of the
/// list is still read.
///
/// `gssapi-with-mic` needs a system Kerberos library and `hostbased` a wire
/// format the SSH stack cannot send — so neither is tried, and neither is
/// dropped in silence.
#[test]
fn a_method_this_build_does_not_have_is_named_and_the_rest_is_read() {
    let config = cfg("Host web-1\n    HostName 192.0.2.10\n    \
         PreferredAuthentications gssapi-with-mic,publickey,password\n");
    let resolved = resolve_with(&config, "web-1", &ResolveOpts::default());

    assert_eq!(
        resolved.auth,
        emuterra_sshconf::AuthPolicy::KeyThenPassword,
        "the methods this build has are still the policy: {:?}",
        resolved.auth
    );
    assert_eq!(
        the_unsupported_methods(&resolved.diagnostics),
        vec!["gssapi-with-mic".to_string()],
        "the method this build does not have is named: {:?}",
        resolved.diagnostics
    );
}

/// The same diagnostic reaches **`emt validate`** and the window's
/// diagnostics panel.
///
/// The two read the **scan**, not the resolution of one alias, so the
/// diagnostic has to be in the scan's own list — a diagnostic that only the
/// resolution carried would reach `emt show` and nothing else.
#[test]
fn the_diagnostic_reaches_the_scan_that_validate_and_the_panel_read() {
    let config = cfg("Host web-1\n    HostName 192.0.2.10\n    \
         PreferredAuthentications hostbased\n");
    let report = config.scan_all(&ResolveOpts::default());

    assert_eq!(
        the_unsupported_methods(&report.diagnostics),
        vec!["hostbased".to_string()],
        "the scan must name the method: {:?}",
        report.diagnostics
    );
}

/// A config that names **only** a method this build does not have falls back
/// to the default order — and says so.
///
/// The fallback is the default order and not an empty plan: a host that
/// cannot be reached with the method the config names is still reachable with
/// the methods this build has, and the person is told which of their own
/// words was not in force.
#[test]
fn a_config_that_names_only_an_unsupported_method_says_so() {
    let config =
        cfg("Host web-1\n    HostName 192.0.2.10\n    PreferredAuthentications hostbased\n");
    let resolved = resolve_with(&config, "web-1", &ResolveOpts::default());

    assert_eq!(
        resolved.auth,
        emuterra_sshconf::AuthPolicy::KeyThenPassword,
        "the default order is the answer: {:?}",
        resolved.auth
    );
    assert_eq!(
        the_unsupported_methods(&resolved.diagnostics),
        vec!["hostbased".to_string()],
        "the method that was ignored is named: {:?}",
        resolved.diagnostics
    );
}

/// The sentence a person reads names the method and says what happened to it.
#[test]
fn the_sentence_names_the_method() {
    let sentence = emuterra_sshconf::unsupported_auth_sentence("gssapi-with-mic");
    assert!(
        sentence.contains("gssapi-with-mic"),
        "the sentence names the method: {sentence}"
    );
    assert!(
        sentence.contains("not supported by this build"),
        "the sentence says what this build does: {sentence}"
    );
    assert!(
        sentence.contains("ignored"),
        "the sentence says what happened to it: {sentence}"
    );
}

/// The table is the two methods this build does not have, and the lookup is
/// case-insensitive.
#[test]
fn the_table_names_the_two_methods_this_build_does_not_have() {
    let methods: Vec<&str> = emuterra_sshconf::UNSUPPORTED_AUTH_METHODS
        .iter()
        .map(|spec| spec.method)
        .collect();
    assert_eq!(
        methods,
        vec!["gssapi-with-mic", "hostbased"],
        "the table is the two methods this build does not have"
    );
    assert!(
        emuterra_sshconf::auth_method_spec_for("GSSAPI-WITH-MIC").is_some(),
        "the lookup is case-insensitive, as `ssh_config(5)` says"
    );
    assert!(
        emuterra_sshconf::auth_method_spec_for("publickey").is_none(),
        "a method this build has is not in the table"
    );
}

// ---------------------------------------------------------------------------
// Where the keyboard-interactive method stands
// ---------------------------------------------------------------------------

/// The default order is `ssh(1)`'s: the keyboard-interactive method **before**
/// the password.
#[test]
fn the_keyboard_interactive_method_is_before_the_password_by_default() {
    let config = cfg("Host web-1\n    HostName 192.0.2.10\n");
    let resolved = resolve_with(&config, "web-1", &ResolveOpts::default());
    assert_eq!(
        resolved.kbd_interactive_order,
        emuterra_sshconf::KbdInteractiveOrder::BeforePassword,
        "the default order is the one `ssh(1)` documents"
    );
}

/// The config's own list decides: a list that names the keyboard-interactive
/// method **after** the password keeps it there.
#[test]
fn the_config_own_list_decides_where_the_method_stands() {
    let after = cfg("Host web-1\n    HostName 192.0.2.10\n    \
         PreferredAuthentications password,keyboard-interactive\n");
    let resolved = resolve_with(&after, "web-1", &ResolveOpts::default());
    assert_eq!(
        resolved.kbd_interactive_order,
        emuterra_sshconf::KbdInteractiveOrder::AfterPassword,
        "the config named the method after the password"
    );

    let before = cfg("Host web-2\n    HostName 192.0.2.11\n    \
         PreferredAuthentications keyboard-interactive,password\n");
    let resolved = resolve_with(&before, "web-2", &ResolveOpts::default());
    assert_eq!(
        resolved.kbd_interactive_order,
        emuterra_sshconf::KbdInteractiveOrder::BeforePassword,
        "the config named the method before the password"
    );
}
