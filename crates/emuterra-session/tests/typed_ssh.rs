use emuterra_session::typed_ssh::{offer_is_allowed, parse_typed_ssh, ParsedSshCommand};

#[test]
fn command_line_parsing_table() {
    let cases = [
        (
            "ssh root@192.0.2.10",
            Some(ParsedSshCommand {
                user: Some("root".into()),
                host: "192.0.2.10".into(),
                port: None,
                identity_file: None,
                jump: None,
            }),
        ),
        (
            "ssh -p 2222 -i ~/.ssh/demo_ed25519 -J jump.example -l deploy app",
            Some(ParsedSshCommand {
                user: Some("deploy".into()),
                host: "app".into(),
                port: Some(2222),
                identity_file: Some("~/.ssh/demo_ed25519".into()),
                jump: Some("jump.example".into()),
            }),
        ),
        (
            "ssh -J user@jump.example:2222,backup.example app",
            Some(ParsedSshCommand {
                user: None,
                host: "app".into(),
                port: None,
                identity_file: None,
                jump: Some("user@jump.example:2222,backup.example".into()),
            }),
        ),
        (
            "ssh -o ProxyJump=user@jump.example:2222 app",
            Some(ParsedSshCommand {
                user: None,
                host: "app".into(),
                port: None,
                identity_file: None,
                jump: Some("user@jump.example:2222".into()),
            }),
        ),
        (
            "ssh -oProxyJump=jump.example,backup.example app",
            Some(ParsedSshCommand {
                user: None,
                host: "app".into(),
                port: None,
                identity_file: None,
                jump: Some("jump.example,backup.example".into()),
            }),
        ),
        (
            "ssh -p2222 deploy@host.example",
            Some(ParsedSshCommand {
                user: Some("deploy".into()),
                host: "host.example".into(),
                port: Some(2222),
                identity_file: None,
                jump: None,
            }),
        ),
        (
            "ssh deploy@host.example -p 2222",
            Some(ParsedSshCommand {
                user: Some("deploy".into()),
                host: "host.example".into(),
                port: Some(2222),
                identity_file: None,
                jump: None,
            }),
        ),
        ("ssh host uptime", None),
        ("ssh host -p 22 uptime", None),
        ("ssh -V", None),
        ("echo ssh root@192.0.2.10", None),
        ("sudo ssh root@192.0.2.10", None),
        ("ssh -p invalid host", None),
        ("ssh -p 22 host -- uptime", None),
    ];

    for (line, expected) in cases {
        assert_eq!(parse_typed_ssh(line).ok(), expected, "{line:?}");
    }
}

#[test]
fn offer_requires_success_and_no_existing_or_suppressed_host() {
    let cases = [
        (true, false, false, true, true),
        (false, false, false, true, false),
        (true, true, false, true, false),
        (true, false, true, true, false),
        (true, false, false, false, false),
    ];
    for (success, bookmarked, never, enabled, expected) in cases {
        assert_eq!(
            offer_is_allowed(success, bookmarked, never, enabled),
            expected,
            "success={success}, bookmarked={bookmarked}, never={never}, enabled={enabled}"
        );
    }
}
