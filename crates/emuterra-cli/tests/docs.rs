//! `emt docs` — the guide from the binary.

use std::process::Output;

fn run(args: &[&str]) -> Output {
    crate::test_profile::cli()
        .args(args)
        .env("NO_COLOR", "1")
        .arg("--config")
        .arg(crate::an_absent_settings_file())
        .env(
            "EMUTERRA_SSH_CONFIG",
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../ci/fixtures/demo/no-such-config"
            ),
        )
        .output()
        .expect("emuterra starts")
}

#[test]
fn list_has_cli_and_index() {
    let o = run(&["docs"]);
    assert!(o.status.success());
    let s = String::from_utf8_lossy(&o.stdout);
    assert!(s.lines().any(|l| l.starts_with("cli ")), "{s}");
    assert!(s.lines().any(|l| l.starts_with("index ")), "{s}");
    assert!(!s.contains("gen-settings-reference"));
}

#[test]
fn topic_prints_the_page_unchanged() {
    let o = run(&["docs", "cli"]);
    assert!(o.status.success());
    let want = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/guide/cli.md"
    ))
    .unwrap();
    assert_eq!(o.stdout, want);
    let o = run(&["docs", "index"]);
    let want = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/guide/README.md"
    ))
    .unwrap();
    assert_eq!(o.stdout, want);
}

#[test]
fn unknown_topic_fails_with_suggestions() {
    let o = run(&["docs", "cl"]);
    assert!(!o.status.success());
    let e = String::from_utf8_lossy(&o.stderr);
    assert!(e.contains("no such topic"), "{e}");
    assert!(e.contains("cli"), "{e}");
}

#[test]
fn json_parses() {
    let o = run(&["--json", "docs"]);
    assert!(o.status.success());
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    let a = v.as_array().unwrap();
    assert!(a
        .iter()
        .any(|r| r["slug"] == "cli" && r["title"].is_string()));
}

/// A topic that is nothing like a page suggests nothing, and a
/// typo suggests the page it was a typo of.
#[test]
fn a_nonsense_topic_suggests_no_page_and_a_typo_does() {
    let o = run(&["docs", "nonesuch"]);
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(!err.contains("new-session"), "{err}");
    assert!(err.contains("run `emt docs` for the list"), "{err}");
    let o = run(&["docs", "clli"]);
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("closest: ") && err.contains("cli"), "{err}");
}
