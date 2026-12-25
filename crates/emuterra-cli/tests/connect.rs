//! `emt connect --dry-run` — the chain, validated and printed.
//!
//! ## What is proved here
//!
//! * a valid chain is **printed** and the exit code is `0`;
//! * a chain that comes back to a host it has already gone through is
//!   **refused** with the exit code `2` and a sentence that names the cycle;
//! * a chain that is deeper than `ssh.jump_max_depth` is refused, and the
//!   message says which bound was crossed;
//! * a `ProxyCommand` is **reported**, not ignored;
//! * the command **connects to nothing**: it has no code path that opens a
//!   socket, and the hosts it names are addresses from RFC 5737 that nothing
//!   answers on.

use emuterra_cli::cmd_connect::{output, ConnectArgs};
use emuterra_cli::{Ctx, EXIT_NOT_FOUND, EXIT_OK, EXIT_USAGE};

/// A context that reads the given config and nothing else.
fn ctx(config: &std::path::Path) -> Ctx {
    Ctx {
        json: false,
        ssh_config: Some(config.to_path_buf()),
        settings_path: Some(config.with_file_name("settings.toml")),
        bookmarks_path: Some(config.with_file_name("bookmarks.toml")),
        vault_path: None,
        ..Default::default()
    }
}

/// A config with the given text, in a directory of its own.
fn config(text: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().expect("the temporary directory");
    let path = dir.path().join("config");
    std::fs::write(&path, text).expect("the config is written");
    (dir, path)
}

/// The valid chain is printed, hop by hop, and the exit code is `0`.
#[test]
fn a_valid_chain_is_printed_and_the_code_is_zero() {
    let (_dir, path) = config(
        "Host bastion\n  HostName 192.0.2.10\n  User deploy\n\
         Host middle\n  HostName 192.0.2.11\n\
         Host web\n  HostName 192.0.2.12\n  ProxyJump bastion, middle\n",
    );
    let out = output(
        &ctx(&path),
        &ConnectArgs {
            alias: "web",
            dry_run: true,
        },
    );
    assert_eq!(out.code, EXIT_OK, "the output was: {out:?}");
    assert!(
        out.stdout.contains("bastion") && out.stdout.contains("middle"),
        "the hops must be printed: {out:?}"
    );
    assert!(
        out.stdout.contains("web"),
        "the host itself must be printed: {out:?}"
    );
    assert!(
        out.stdout.contains("192.0.2.10"),
        "the address each hop is reached at must be printed: {out:?}"
    );
}

/// The order of the hops is the file's.
#[test]
fn the_hops_are_printed_in_the_order_they_are_used() {
    let (_dir, path) = config(
        "Host bastion\n  HostName 192.0.2.10\n\
         Host middle\n  HostName 192.0.2.11\n\
         Host web\n  HostName 192.0.2.12\n  ProxyJump bastion, middle\n",
    );
    let out = output(
        &ctx(&path),
        &ConnectArgs {
            alias: "web",
            dry_run: true,
        },
    );
    let bastion = out.stdout.find("bastion").expect("the hop is printed");
    let middle = out.stdout.find("middle").expect("the hop is printed");
    assert!(bastion < middle, "the first hop is dialled first: {out:?}");
}

/// A cycle is refused: the exit code is `2` and the message says why.
#[test]
fn a_cycle_is_refused_with_the_usage_code() {
    let (_dir, path) = config(
        "Host a\n  HostName 192.0.2.10\n  ProxyJump b\n\
         Host b\n  HostName 192.0.2.11\n  ProxyJump a\n",
    );
    let out = output(
        &ctx(&path),
        &ConnectArgs {
            alias: "a",
            dry_run: true,
        },
    );
    assert_eq!(out.code, EXIT_USAGE, "the output was: {out:?}");
    assert!(
        out.stderr.contains("comes back"),
        "the message must say that the chain comes back to itself: {out:?}"
    );
    assert!(
        out.stdout.is_empty(),
        "a refused chain prints nothing on stdout: {out:?}"
    );
}

/// A chain that is deeper than the bound is refused, and the message names
/// the bound.
#[test]
fn a_chain_deeper_than_the_bound_is_refused() {
    let mut text = String::new();
    for i in 0..7 {
        text.push_str(&format!("Host h{i}\n  HostName 192.0.2.{i}\n"));
    }
    text.push_str("Host h6\n  ProxyJump h0,h1,h2,h3,h4,h5\n");
    let (_dir, path) = config(&text);
    let out = output(
        &ctx(&path),
        &ConnectArgs {
            alias: "h6",
            dry_run: true,
        },
    );
    assert_eq!(out.code, EXIT_USAGE, "the output was: {out:?}");
    assert!(
        out.stderr.contains("ssh.jump_max_depth"),
        "the message must name the bound that was crossed: {out:?}"
    );
}

/// A `ProxyCommand` is reported: this build does not run it, and a person who
/// wrote one must be told.
#[test]
fn a_proxy_command_is_reported_and_not_ignored() {
    let (_dir, path) =
        config("Host web\n  HostName 192.0.2.12\n  ProxyCommand ssh -W %h:%p bastion\n");
    let out = output(
        &ctx(&path),
        &ConnectArgs {
            alias: "web",
            dry_run: true,
        },
    );
    assert_eq!(out.code, EXIT_OK, "the output was: {out:?}");
    assert!(
        out.stdout.contains("ProxyCommand") || out.stdout.contains("proxy_command"),
        "the `ProxyCommand` must be reported: {out:?}"
    );
    assert!(
        out.stdout.contains("does not run"),
        "the report must say that this build does not run it: {out:?}"
    );
}

/// Without `--dry-run` the command refuses: this build has no `connect` that
/// opens a session.
#[test]
fn without_the_dry_run_the_command_refuses() {
    let (_dir, path) = config("Host web\n  HostName 192.0.2.12\n");
    let out = output(
        &ctx(&path),
        &ConnectArgs {
            alias: "web",
            dry_run: false,
        },
    );
    assert_eq!(out.code, EXIT_USAGE, "the output was: {out:?}");
    assert!(
        out.stderr.contains("--dry-run"),
        "the message must say what to do instead: {out:?}"
    );
}

/// A host that is not in the config: the same answer `emt show` gives.
#[test]
fn an_unknown_host_is_not_found() {
    let (_dir, path) = config("Host web\n  HostName 192.0.2.12\n");
    let out = output(
        &ctx(&path),
        &ConnectArgs {
            alias: "nope",
            dry_run: true,
        },
    );
    assert_eq!(out.code, EXIT_NOT_FOUND, "the output was: {out:?}");
    assert!(
        out.stderr.contains("no host named"),
        "the message must name the host it did not find: {out:?}"
    );
}

/// The JSON contract: the chain, the bound, and the `ProxyCommand`.
#[test]
fn the_json_carries_the_chain() {
    let (_dir, path) = config(
        "Host bastion\n  HostName 192.0.2.10\n\
         Host web\n  HostName 192.0.2.12\n  ProxyJump bastion\n",
    );
    let mut context = ctx(&path);
    context.json = true;
    let out = output(
        &context,
        &ConnectArgs {
            alias: "web",
            dry_run: true,
        },
    );
    assert_eq!(out.code, EXIT_OK, "the output was: {out:?}");
    let json: serde_json::Value = serde_json::from_str(&out.stdout).expect("the output is JSON");
    let chain = json["chain"].as_array().expect("the chain is an array");
    assert_eq!(chain.len(), 2, "the hop and the host: {json}");
    assert_eq!(chain[0]["alias"], "bastion");
    assert_eq!(chain[1]["alias"], "web");
    assert_eq!(json["max_depth"], 5);
}
