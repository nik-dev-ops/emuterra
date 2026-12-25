//! The command line in the resolver.
//!
//! The claim of this file: **the command line is obtained first**, and the
//! rule of `ssh_config(5)` — "the first obtained value for each parameter is
//! used" — therefore makes a value given on the command line **win** over the
//! same value in `~/.ssh/config`.
//!
//! Every test here reads **no** file of the person who runs it: the config is
//! a string, the directory of the `ssh_dir` is a temporary one, and the host
//! names are examples (`web-1`, `db-1`).

use emuterra_sshconf::{
    parse, parse_dash_o, resolve_with, JumpHop, ResolveOpts, ResolvedHost, COMMAND_LINE_SOURCE,
};
use std::path::{Path, PathBuf};

/// The options of a resolution with a command line.
///
/// The `ssh_dir` is a **temporary** directory: no test may read the person's
/// own `~/.ssh`, and a config with no `Include` never looks at it anyway.
fn opts(command_line: Vec<(&str, &str)>) -> ResolveOpts {
    ResolveOpts {
        ssh_dir: std::env::temp_dir(),
        max_depth: 5,
        command_line: command_line
            .into_iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect(),
    }
}

/// The options of a resolution with **no** command line.
fn opts_without_a_command_line() -> ResolveOpts {
    ResolveOpts {
        ssh_dir: std::env::temp_dir(),
        max_depth: 5,
        command_line: Vec::new(),
    }
}

/// The resolution of a config with a command line.
fn resolve(src: &str, alias: &str, command_line: Vec<(&str, &str)>) -> ResolvedHost {
    let cfg = parse(src, Path::new("t.conf"));
    resolve_with(&cfg, alias, &opts(command_line))
}

/// The resolution of a config with **no** command line.
fn resolve_alone(src: &str, alias: &str) -> ResolvedHost {
    let cfg = parse(src, Path::new("t.conf"));
    resolve_with(&cfg, alias, &opts_without_a_command_line())
}

/// The hop of a chain, written out.
fn hop(host: &str) -> JumpHop {
    JumpHop {
        user: None,
        host: host.to_string(),
        port: None,
    }
}

#[test]
fn a_command_line_option_wins_over_the_config() {
    let config = "Host web-1\n    Port 2200\n    User deploy\n";

    // Without a command line the config is in force.
    let plain = resolve_alone(config, "web-1");
    assert_eq!(
        plain.port, 2200,
        "the config's own port must be the one in force without a command line"
    );

    // With one, the command line wins — it is obtained first.
    let host = resolve(config, "web-1", vec![("Port", "2222")]);
    assert_eq!(
        host.port, 2222,
        "the command line is obtained first, so it wins over the file"
    );

    // And the origin says where the value came from.
    let origin = host.origins.get("port").expect("the port has an origin");
    assert_eq!(
        origin.file.to_string_lossy(),
        COMMAND_LINE_SOURCE,
        "a value from the command line is reported from the command line"
    );
    assert_eq!(origin.line, 0, "a command line has no line number");
}

#[test]
fn a_command_line_option_wins_over_the_config_for_every_kind_of_value() {
    let config = "Host web-1\n    Port 2200\n    User deploy\n    HostName db-1\n";

    let host = resolve(
        config,
        "web-1",
        vec![
            ("Port", "2222"),
            ("User", "operator"),
            ("HostName", "app-2"),
        ],
    );
    assert_eq!(host.port, 2222, "the port is the command line's");
    assert_eq!(host.user, "operator", "the user is the command line's");
    assert_eq!(host.hostname, "app-2", "the hostname is the command line's");
}

#[test]
fn a_dash_o_with_an_equals_and_with_a_space_are_the_same() {
    let with_equals = parse_dash_o("Port=2222").expect("the option is a directive");
    let with_a_space = parse_dash_o("Port 2222").expect("the option is a directive");
    let with_spaces_around = parse_dash_o("Port = 2222").expect("the option is a directive");

    assert_eq!(
        with_equals, with_a_space,
        "`Key=Value` and `Key Value` are the same directive"
    );
    assert_eq!(
        with_equals, with_spaces_around,
        "`Key = Value` is the same directive as well"
    );
    assert_eq!(
        with_equals,
        ("Port".to_string(), "2222".to_string()),
        "the key and the value are the two halves of the option"
    );

    // And the **resolution** is the same, not only the parse: a parser that
    // answered the same for two spellings and a resolver that read them
    // differently would be two bugs in two places.
    let a = resolve(
        "Host web-1\n",
        "web-1",
        vec![(with_equals.0.as_str(), with_equals.1.as_str())],
    );
    let b = resolve(
        "Host web-1\n",
        "web-1",
        vec![(with_a_space.0.as_str(), with_a_space.1.as_str())],
    );
    assert_eq!(a.port, b.port, "both spellings resolve to the same port");
    assert_eq!(a.port, 2222, "and the port is the one that was asked for");
}

#[test]
fn an_unknown_directive_is_named() {
    let error = parse_dash_o("Nonsense yes").expect_err("the directive does not exist");
    assert!(
        error.contains("Nonsense"),
        "the error must name the directive: {error}"
    );

    // A directive that exists but whose name is written in another case is
    // **not** an unknown directive: `ssh_config(5)`: "Keywords are case
    // insensitive."
    assert!(
        parse_dash_o("port 2222").is_ok(),
        "a keyword is case insensitive"
    );
}

#[test]
fn an_option_without_a_value_or_without_a_directive_is_refused() {
    assert!(
        parse_dash_o("Port").is_err(),
        "a directive without a value is refused"
    );
    assert!(parse_dash_o("   ").is_err(), "an empty option is refused");
    assert!(
        parse_dash_o("=2222").is_err(),
        "an option without a directive is refused"
    );
}

#[test]
fn a_command_line_proxyjump_replaces_the_files() {
    // The file says `none`, which in the file **clears** an inherited chain.
    let config = "Host *\n    ProxyJump db-1\nHost web-1\n    ProxyJump none\n";

    // Without a command line the `none` is in force: the chain is empty.
    let plain = resolve_alone(config, "web-1");
    assert!(
        plain.proxy_jump.is_empty(),
        "`ProxyJump none` in the file clears the inherited chain: {:?}",
        plain.proxy_jump
    );

    // With one, the command line wins: it is obtained before the file is read,
    // and the file's `none` was obtained second.
    let host = resolve(config, "web-1", vec![("ProxyJump", "bastion")]);
    assert_eq!(
        host.proxy_jump,
        vec![hop("bastion")],
        "the chain of the command line is the one in force"
    );
}

#[test]
fn a_command_line_proxyjump_none_clears_the_files_chain() {
    // The other direction: a `none` **on the command line** is obtained first,
    // so the chain of the file does not come back.
    let config = "Host web-1\n    ProxyJump db-1\n";
    let host = resolve(config, "web-1", vec![("ProxyJump", "none")]);
    assert!(
        host.proxy_jump.is_empty(),
        "the `none` of the command line was obtained first: {:?}",
        host.proxy_jump
    );
}

#[test]
fn a_dash_o_identity_file_is_added_before_the_files() {
    let config =
        "Host web-1\n    IdentityFile ~/.ssh/id_config\n    IdentityFile ~/.ssh/id_other\n";

    let host = resolve(
        config,
        "web-1",
        vec![("IdentityFile", "~/.ssh/id_command_line")],
    );
    assert_eq!(
        host.identity_files,
        vec![
            "~/.ssh/id_command_line".to_string(),
            "~/.ssh/id_config".to_string(),
            "~/.ssh/id_other".to_string(),
        ],
        "the key of the command line is the first one tried"
    );
}

#[test]
fn the_command_line_reaches_every_host_and_the_file_still_applies() {
    // The command line is global — it is not a `Host` block of its own — so it
    // reaches every alias, and a value it does not name still comes from the
    // file.
    let config = "Host web-1\n    Port 2200\nHost db-1\n    Port 2201\n";

    let web = resolve(config, "web-1", vec![("User", "operator")]);
    let db = resolve(config, "db-1", vec![("User", "operator")]);

    assert_eq!(
        web.user, "operator",
        "the command line reaches the first host"
    );
    assert_eq!(
        db.user, "operator",
        "the command line reaches the second host"
    );
    assert_eq!(web.port, 2200, "the file's own value is still in force");
    assert_eq!(db.port, 2201, "and for the other host too");
}

#[test]
fn a_command_line_algorithm_list_wins_over_the_files() {
    // The algorithm lists are the one kind of directive that is **not**
    // first-obtained-value: the last one wins, so the command line has to be
    // applied after the file to win.
    let config = "Host web-1\n    Ciphers aes256-gcm@openssh.com\n";

    let plain = resolve_alone(config, "web-1");
    assert_eq!(
        plain.ciphers,
        vec!["aes256-gcm@openssh.com".to_string()],
        "without a command line the file's list is in force"
    );

    let host = resolve(config, "web-1", vec![("Ciphers", "aes128-ctr")]);
    assert_eq!(
        host.ciphers,
        vec!["aes128-ctr".to_string()],
        "the command line's algorithm list wins over the file's"
    );
}

#[test]
fn a_command_line_value_is_reported_from_the_command_line() {
    let config = "Host web-1\n    Port 2200\n";
    let host = resolve(config, "web-1", vec![("User", "operator")]);

    let user = host.origins.get("user").expect("the user has an origin");
    assert_eq!(
        user.file.to_string_lossy(),
        COMMAND_LINE_SOURCE,
        "the user came from the command line"
    );
    let port = host.origins.get("port").expect("the port has an origin");
    assert_eq!(
        port.file,
        PathBuf::from("t.conf"),
        "the port came from the file, and the file says so"
    );
}
